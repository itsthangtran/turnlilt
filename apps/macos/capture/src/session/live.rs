//! Waiting during a device session. Every wait goes through [`Watch::tick`], which empties the ring
//! of the open recording and notices when the script that started the session is gone.

use std::io::BufRead;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::thread;
use std::time::{Duration, Instant};

use turnlilt_core::audio::{CaptureInput, Consumer, Gate, InputAccess, InputEvent, InputProblem};

use crate::Report;

const TICK: Duration = Duration::from_millis(50);
/// Up to when a check may answer, with and without access. A shorter one for a denied app would hide
/// a late false pass. A check says after five seconds that it could not test.
const CHECK_LIMIT: Duration = Duration::from_millis(5_500);
/// The same for a check that has not said yet that it heard only zeros. The output may take five
/// seconds to start, and the zeros count two seconds later.
const LATE_LIMIT: Duration = Duration::from_millis(7_500);
const CLOSE_LIMIT: Duration = Duration::from_secs(10);

/// The script has ended, so nobody would end this process or read its results.
#[derive(Debug, PartialEq, Eq)]
pub struct CallerGone;

pub fn is_running(process: u32) -> bool {
    // Zero and negative numbers would mean groups of processes.
    let Some(process) = i32::try_from(process).ok().filter(|process| *process > 0) else {
        return false;
    };
    // SAFETY: signal 0 sends nothing. It only asks whether the process exists.
    let answer = unsafe { libc::kill(process, 0) };
    answer == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Gives each command to `play`, and repeats the last one several times per second. Returns when the
/// commands end or the process `caller` does.
pub fn follow(commands: &Receiver<String>, caller: u32, mut play: impl FnMut(&str)) {
    let mut command = String::new();
    while is_running(caller) {
        match commands.recv_timeout(4 * TICK) {
            Ok(next) => command = next,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        play(&command);
    }
}

/// What a recording delivered since the last look. No samples are kept.
#[derive(Debug, Default)]
pub struct Heard {
    pub callbacks: u64,
    pub frames: u64,
    pub not_zero: u64,
    pub peak: f32,
    pub gaps: Vec<u64>,
    pub first_sound: Option<u64>,
    pub events: Vec<String>,
}

pub struct Recording {
    pub input: Box<dyn CaptureInput>,
    events: Receiver<InputEvent>,
    ring: Option<(Consumer, Gate)>,
    samples: Vec<f32>,
    heard: Heard,
    /// The answer to a check, once there is one.
    pub checked: Option<Result<InputAccess, InputProblem>>,
    needs_access: bool,
    overloads: Option<u32>,
}

impl Recording {
    pub fn new(start: impl FnOnce(Report) -> Box<dyn CaptureInput>) -> Self {
        let (sender, events) = channel();
        Self {
            input: start(Box::new(move |event| drop(sender.send(event)))),
            events,
            ring: None,
            samples: Vec::new(),
            heard: Heard::default(),
            checked: None,
            needs_access: false,
            overloads: None,
        }
    }

    /// Returns what came since the last call.
    pub fn heard(&mut self) -> Heard {
        self.poll();
        std::mem::take(&mut self.heard)
    }

    fn poll(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            self.heard.events.push(format!("{event:?}"));
            match event {
                InputEvent::Opened { consumer, gate, .. } => {
                    gate.open();
                    self.ring = Some((consumer, gate));
                }
                InputEvent::NeedsAccess => self.needs_access = true,
                InputEvent::Checked(answer) => self.checked = Some(answer),
                InputEvent::Closed { overloads } => self.overloads = Some(overloads),
                _ => {}
            }
        }
        let Some((consumer, _)) = &mut self.ring else {
            return;
        };
        let heard = &mut self.heard;
        while let Some(batch) = consumer.read(&mut self.samples) {
            heard.callbacks += 1;
            heard.frames += self.samples.len() as u64;
            heard.gaps.extend(batch.gap.map(|gap| gap.end - gap.start));
            for sample in &self.samples {
                heard.peak = heard.peak.max(sample.abs());
                heard.not_zero += u64::from(*sample != 0.0);
            }
            if heard.not_zero > 0 {
                heard.first_sound.get_or_insert(batch.host_time);
            }
        }
    }

    fn start_closing(&mut self) {
        if let Some((_, gate)) = &self.ring {
            gate.close();
        }
        self.input.close();
    }
}

/// How one check went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checked {
    pub answer: Option<Result<InputAccess, InputProblem>>,
    /// Whether it said that it heard only zeros although it ran.
    pub needed_access: bool,
    pub time: Duration,
}

/// Everything that a wait has to look after.
pub struct Watch<R> {
    caller: u32,
    typed: R,
    recording: Option<Recording>,
}

impl<R: BufRead> Watch<R> {
    /// `caller` is the process ID of the script, and `typed` grows by what the owner types.
    pub fn new(caller: u32, typed: R) -> Self {
        Self {
            caller,
            typed,
            recording: None,
        }
    }

    /// Follows a recording from now on.
    pub fn record(&mut self, recording: Recording) {
        self.recording = Some(recording);
    }

    pub fn tick(&mut self) -> Result<(), CallerGone> {
        if !is_running(self.caller) {
            return Err(CallerGone);
        }
        thread::sleep(TICK);
        if let Some(recording) = &mut self.recording {
            recording.poll();
        }
        Ok(())
    }

    /// Returns what the recording delivered since the last look, without waiting.
    pub fn heard(&mut self) -> Heard {
        self.recording
            .as_mut()
            .map(Recording::heard)
            .unwrap_or_default()
    }

    /// Waits, and returns what the recording delivered since the last look.
    pub fn listen(&mut self, time: Duration) -> Result<Heard, CallerGone> {
        let start = Instant::now();
        while start.elapsed() < time {
            self.tick()?;
        }
        Ok(self.heard())
    }

    /// Shows a question and waits for the answer. What the owner typed before it is no answer.
    pub fn ask(&mut self, show: impl FnOnce()) -> Result<String, CallerGone> {
        while let Ok(early) = self.typed.fill_buf().map(<[u8]>::len)
            && early > 0
        {
            self.typed.consume(early);
        }
        show();
        self.line()
    }

    fn line(&mut self) -> Result<String, CallerGone> {
        let mut line = String::new();
        // The file grows while the owner types, so its end is not the end.
        while !line.ends_with('\n') {
            if self.typed.read_line(&mut line).unwrap_or(0) == 0 {
                self.tick()?;
            }
        }
        Ok(line.trim().to_owned())
    }

    /// One check, until it answers or its time is over.
    pub fn check(
        &mut self,
        start: impl FnOnce(Report) -> Box<dyn CaptureInput>,
    ) -> Result<Checked, CallerGone> {
        let mut check = Recording::new(start);
        let start = Instant::now();
        check.input.check();
        while check.checked.is_none() {
            let limit = if check.needs_access {
                CHECK_LIMIT
            } else {
                LATE_LIMIT
            };
            if start.elapsed() > limit {
                break;
            }
            self.tick()?;
            check.poll();
        }
        let checked = Checked {
            answer: check.checked,
            needed_access: check.needs_access,
            time: start.elapsed(),
        };
        self.close(check)?;
        Ok(checked)
    }

    /// Whether a check proves access. One that could not test proves nothing, so it gets a second
    /// chance.
    pub fn has_access(
        &mut self,
        start: impl Fn(Report) -> Box<dyn CaptureInput>,
    ) -> Result<bool, CallerGone> {
        for _ in 0..2 {
            if self.check(&start)?.answer == Some(Ok(InputAccess::Works)) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Closes a device and says how long that took.
    pub fn close(&mut self, mut recording: Recording) -> Result<String, CallerGone> {
        recording.start_closing();
        let start = Instant::now();
        while start.elapsed() < CLOSE_LIMIT {
            recording.poll();
            if let Some(overloads) = recording.overloads {
                return Ok(format!(
                    "closed after {:?}, {overloads} overloads",
                    start.elapsed()
                ));
            }
            self.tick()?;
        }
        Ok(format!("NOT CLOSED within {CLOSE_LIMIT:?}"))
    }

    /// Closes the recording that is followed.
    pub fn stop(&mut self) -> Result<String, CallerGone> {
        match self.recording.take() {
            Some(recording) => self.close(recording),
            None => Ok("nothing was open".into()),
        }
    }
}

impl<R> Drop for Watch<R> {
    /// Without the script nobody waits any more, so this waits only a moment.
    fn drop(&mut self) {
        let Some(mut recording) = self.recording.take() else {
            return;
        };
        recording.start_closing();
        for _ in 0..20 {
            recording.poll();
            if recording.overloads.is_some() {
                return;
            }
            thread::sleep(TICK);
        }
    }
}

#[cfg(test)]
mod tests;
