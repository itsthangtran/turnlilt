use std::fs::File;
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::channel;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use turnlilt_capture_macos::session::{
    CallerGone, Heard, Recording, Tone, Watch, follow, system_audio_of, unchecked_system_audio_of,
};
use turnlilt_capture_macos::{now, system_audio};
use turnlilt_core::audio::InputAccess;

type Result<T = ()> = std::result::Result<T, CallerGone>;

/// Soft but audible.
const TONE: f32 = 0.01;
const RUNS: u32 = 20;

/// `helper <script>` or `session <part> <directory> <script>`, where the script is a process ID.
pub fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    let Some((script, arguments)) = arguments.split_last() else {
        return ExitCode::from(64);
    };
    let Ok(script) = script.parse() else {
        return ExitCode::from(64);
    };
    match arguments {
        ["helper"] => {
            help(script);
            ExitCode::SUCCESS
        }
        ["session", part, directory] => match Session::new(Path::new(directory), script) {
            Ok(session) => session.run(part, script),
            Err(_) => ExitCode::FAILURE,
        },
        _ => ExitCode::from(64),
    }
}

/// The helper process: plays what its standard input names, until that or the script ends.
fn help(script: u32) {
    let (sender, commands) = channel();
    thread::spawn(move || {
        for line in io::stdin().lines().map_while(std::result::Result::ok) {
            if sender.send(line).is_err() {
                return;
            }
        }
    });
    let mut tone = Tone::default();
    let mut output = 0;
    follow(&commands, script, |command| {
        tone.play(match command {
            "tone" => Some(TONE),
            "zeros" => Some(0.0),
            _ => None,
        });
        if tone.output() != output {
            output = tone.output();
            // Not `println!`, which would panic once the session has ended.
            let _ = writeln!(io::stdout(), "{output}");
        }
    });
}

struct Helper {
    process: Child,
    /// The ID of the output that it plays through, or 0.
    output: Arc<AtomicU32>,
}

impl Helper {
    fn start(script: u32) -> io::Result<Self> {
        let mut process = Command::new(std::env::current_exe()?)
            .args(["helper", &script.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let output = Arc::new(AtomicU32::new(0));
        if let Some(lines) = process.stdout.take() {
            let output = Arc::clone(&output);
            thread::spawn(move || {
                for line in BufReader::new(lines)
                    .lines()
                    .map_while(std::result::Result::ok)
                {
                    output.store(line.parse().unwrap_or(0), Ordering::Relaxed);
                }
            });
        }
        let mut helper = Self { process, output };
        helper.play("zeros");
        Ok(helper)
    }

    fn output(&self) -> u32 {
        self.output.load(Ordering::Relaxed)
    }

    /// `tone`, `zeros` or `nothing`.
    fn play(&mut self, what: &str) {
        if let Some(input) = &mut self.process.stdin {
            let _ = writeln!(input, "{what}");
        }
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        drop(self.process.stdin.take());
        let _ = self.process.wait();
    }
}

struct Session {
    watch: Watch<BufReader<File>>,
    out: File,
}

impl Session {
    fn new(directory: &Path, script: u32) -> io::Result<Self> {
        Ok(Self {
            watch: Watch::new(script, BufReader::new(File::open(directory.join("in"))?)),
            out: File::options().append(true).open(directory.join("out"))?,
        })
    }

    fn say(&mut self, text: &str) {
        let _ = writeln!(self.out, "{text}");
    }

    /// A result, which `run.sh` also collects in the summary.
    fn note(&mut self, name: &str, value: &str) {
        self.say(&format!("  = {name}: {value}"));
    }

    fn note_heard(&mut self, name: &str, heard: &Heard) {
        let Heard {
            callbacks,
            frames,
            not_zero,
            peak,
            gaps,
            events,
            ..
        } = heard;
        let value = format!(
            "{callbacks} callbacks, {frames} frames, {not_zero} not zero, peak {peak}, gaps {gaps:?}, events {events:?}"
        );
        self.note(name, &value);
    }

    /// Waits until the owner presses Return, and returns what was typed.
    fn ask(&mut self, question: &str) -> Result<String> {
        let out = &mut self.out;
        self.watch.ask(|| {
            let _ = writeln!(out, "\n>>> {question}");
        })
    }

    fn run(mut self, part: &str, script: u32) -> ExitCode {
        let mut helper = match Helper::start(script) {
            Ok(helper) => helper,
            Err(error) => {
                self.note("helper", &format!("FAILED: {error}"));
                return ExitCode::FAILURE;
            }
        };
        match self.steps(part, &mut helper) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) | Err(CallerGone) => ExitCode::FAILURE,
        }
    }

    fn steps(&mut self, part: &str, helper: &mut Helper) -> Result<bool> {
        // Core Audio knows the helper only once it has used audio.
        self.watch.listen(Duration::from_secs(1))?;
        if part == "denied" && !self.denied(helper)? {
            return Ok(false);
        }
        // Without access the rest would only look like a result.
        if !self.watch.has_access(system_audio)? {
            self.note("access before step 4", "false");
            self.say("\nTurnlilt could not prove that it has access to system audio, so the session stops here. Steps 4 to 6 were not tested.");
            let switched_on = self.ask("Is Turnlilt switched on under System Audio Recording Only? Type y or n. Press Return.")?;
            self.note("switched on in System Settings", &switched_on);
            self.say("If it is off, turn it on and run this script again with the word allowed.");
            return Ok(false);
        }
        self.allowed(helper)?;
        Ok(true)
    }

    fn tests(&mut self, name: &str, runs: u32) -> Result {
        let (mut works, mut unknown, mut zeros, mut none, mut problems) = (0, 0, 0, 0, 0);
        let mut slowest = Duration::ZERO;
        for _ in 0..runs {
            let checked = self.watch.check(system_audio)?;
            match checked.answer {
                Some(Ok(InputAccess::Works)) => {
                    works += 1;
                    slowest = slowest.max(checked.time);
                }
                Some(Ok(InputAccess::Unknown)) => unknown += 1,
                Some(Err(_)) => problems += 1,
                None if checked.needed_access => zeros += 1,
                None => none += 1,
            }
        }
        let value = format!(
            "{works} of {runs} heard the signal, slowest {slowest:?}, {unknown} could not test, {zeros} heard only zeros, {none} did not answer, {problems} failed"
        );
        self.note(name, &value);
        Ok(())
    }

    /// Asks for another output until the helper plays through one. False when the owner skips that.
    fn changes_output(&mut self, helper: &Helper, name: &str, question: &str) -> Result<bool> {
        // A slow output that only now starts is no change.
        let start = Instant::now();
        while helper.output() == 0 {
            if start.elapsed() > Duration::from_secs(15) {
                self.note(name, "NOT COUNTED, the tone did not start");
                return Ok(false);
            }
            self.watch.tick()?;
        }
        let before = helper.output();
        let mut question = question.to_owned();
        loop {
            if self.ask(&question)? == "s" {
                self.note(name, "SKIPPED");
                return Ok(false);
            }
            // The helper looks several times per second.
            for _ in 0..60 {
                let after = helper.output();
                if after != before && after != 0 {
                    self.note(name, &format!("from output {before} to {after}"));
                    return Ok(true);
                }
                self.watch.tick()?;
            }
            self.note(name, &format!("NOT COUNTED, still output {before}"));
            question = "The sound output has not changed. Choose another one and press Return, or type s and press Return to skip this.".into();
        }
    }

    /// False when the permission needs a new process.
    fn denied(&mut self, helper: &mut Helper) -> Result<bool> {
        self.say("\nStep 1 of 6. macOS asks whether an app may record system audio.");
        let mut check = Recording::new(system_audio);
        check.input.check();
        let name = self.ask(
            "Do not click in the macOS window yet. Type the name of the app that it shows, or - if no window appears. Press Return.",
        )?;
        self.note("name in the question", &name);
        let heard = check.heard();
        self.note("events before the answer", &format!("{:?}", heard.events));
        self.ask("Click Don't Allow in the macOS window. Then press Return here.")?;
        self.watch.listen(Duration::from_secs(12))?;
        let heard = check.heard();
        self.note("events after Don't Allow", &format!("{:?}", heard.events));
        let again = self.ask("Did macOS ask again since then? Type y or n. Press Return.")?;
        self.note("asked again", &again);
        self.watch.close(check)?;

        self.say(
            "\nStep 2 of 6. What a denied app gets. Wait two to three minutes. You may hear a soft tone.",
        );
        self.tests("checks while denied, which must be 0", RUNS)?;
        helper.play("tone");
        let pid = helper.process.id();
        let mut denied = Recording::new(|report| unchecked_system_audio_of(pid, report));
        denied.input.open();
        self.watch.record(denied);
        let heard = self.watch.listen(Duration::from_secs(4))?;
        self.note_heard("recording a tone while denied", &heard);
        let closed = self.watch.stop()?;
        self.note("closing it", &closed);
        helper.play("nothing");

        self.say("\nStep 3 of 6. Open System Settings, Privacy & Security, Screen & System Audio Recording.");
        self.say("Under System Audio Recording Only, turn on Turnlilt. If macOS wants to quit it, choose Later.");
        self.say("This step goes on by itself. It waits for at most two minutes.");
        let start = Instant::now();
        let mut answer = None;
        while answer != Some(Ok(InputAccess::Works)) && start.elapsed() < Duration::from_secs(120) {
            answer = self.watch.check(system_audio)?.answer;
        }
        let passed = answer == Some(Ok(InputAccess::Works));
        let value = format!("{passed}, after {:?}", start.elapsed());
        self.note("access worked without a restart", &value);
        Ok(passed)
    }

    fn allowed(&mut self, helper: &mut Helper) -> Result {
        self.say("\nStep 4 of 6. What an allowed app gets. Wait about 45 seconds. You hear a soft tone twice.");
        self.tests("checks while allowed, which must be all", RUNS)?;
        let pid = helper.process.id();
        helper.play("nothing");
        let mut recording = Recording::new(|report| system_audio_of(pid, report));
        recording.input.check();
        recording.input.open();
        self.watch.record(recording);
        let heard = self.watch.listen(Duration::from_secs(5))?;
        self.note_heard("nothing plays", &heard);
        let start = now();
        helper.play("tone");
        let heard = self.watch.listen(Duration::from_secs(3))?;
        self.note_heard("a tone plays", &heard);
        let delay = heard
            .first_sound
            .map(|time| time.saturating_sub(start) / 1_000_000);
        self.note(
            "first sound after the request, in ms",
            &format!("{delay:?}"),
        );
        helper.play("zeros");
        // Longer than the limits, so that a wrong end shows.
        let heard = self.watch.listen(Duration::from_secs(7))?;
        self.note_heard("an app plays silence", &heard);
        // Long enough that the recording says how long it has been silent.
        helper.play("nothing");
        let heard = self.watch.listen(Duration::from_secs(14))?;
        self.note_heard("a longer silence", &heard);
        helper.play("tone");
        let heard = self.watch.listen(Duration::from_secs(2))?;
        self.note_heard("the tone again", &heard);
        helper.play("nothing");

        self.ask("Step 5 of 6. Mute the Mac's sound with the mute key. Then press Return.")?;
        self.tests("checks while muted, which must be all", 5)?;
        self.ask("Turn the sound on again. Then press Return.")?;
        let heard = self.watch.heard();
        self.note_heard("while the sound was off", &heard);

        helper.play("tone");
        if self.changes_output(
            helper,
            "the change of output",
            "A tone plays. Change the sound output to another device in System Settings, Sound. Then press Return. Without another device, type s and press Return.",
        )? {
            // Holds everything since the change, because the wait above read the ring too. The time
            // after it is enough for a rebuild.
            let heard = self.watch.listen(Duration::from_secs(5))?;
            self.note_heard("around the change of output", &heard);
            let heard = self.watch.listen(Duration::from_secs(2))?;
            self.note_heard("five seconds later", &heard);
            if self.changes_output(
                helper,
                "the change back",
                "Change the output back. Then press Return.",
            )? {
                let heard = self.watch.listen(Duration::from_secs(5))?;
                self.note_heard("around the change back", &heard);
            }
        }
        helper.play("nothing");

        let (clock, wall) = (now(), SystemTime::now());
        self.ask(
            "Step 6 of 6. Choose Sleep in the Apple menu, wait 15 seconds, wake the Mac and unlock it. Then press Return.",
        )?;
        let clock = Duration::from_nanos(now() - clock);
        let wall = wall.elapsed().unwrap_or_default();
        let value = format!("the audio clock moved {clock:?}, the time of day {wall:?}");
        self.note("sleep", &value);
        let heard = self.watch.listen(Duration::from_secs(5))?;
        self.note_heard("around the sleep", &heard);
        helper.play("tone");
        let heard = self.watch.listen(Duration::from_secs(3))?;
        self.note_heard("a tone after the sleep", &heard);
        helper.play("nothing");
        let closed = self.watch.stop()?;
        self.note("closing", &closed);
        self.say("\nDone.");
        Ok(())
    }
}
