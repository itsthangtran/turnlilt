use std::cell::RefCell;
use std::io::{self, BufReader, Read};
use std::process::Command;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use turnlilt_core::audio::{Producer, audio_port};

use super::*;

const RATE: u32 = 8_000;
const FIVE_SECONDS: usize = 5 * RATE as usize;

/// A device whose audio comes only when a test says so.
#[derive(Clone)]
struct Source(Arc<Mutex<(Producer, u64)>>);

impl Source {
    /// An open recording and what feeds it.
    fn open() -> (Self, Recording) {
        let (producer, consumer, gate) = audio_port(RATE).unwrap();
        let mut opened = Some((consumer, gate));
        let recording = Recording::new(|mut report| {
            let (consumer, gate) = opened.take().unwrap();
            report(InputEvent::Opened {
                rate: RATE,
                consumer,
                gate,
            });
            Box::new(Stub {
                report,
                on_check: None,
            })
        });
        (Self(Arc::new(Mutex::new((producer, 0)))), recording)
    }

    /// Half of what the ring holds, so three of these without a reader lose audio.
    fn deliver_five_seconds(&self) {
        let (producer, frame) = &mut *self.0.lock().unwrap();
        for _ in 0..50 {
            let samples = [0.5; FIVE_SECONDS / 50];
            producer.push(samples, *frame, 0);
            *frame += samples.len() as u64;
        }
    }
}

struct Stub {
    report: Report,
    on_check: Option<Source>,
}

impl CaptureInput for Stub {
    fn check(&mut self) {
        if let Some(source) = &self.on_check {
            source.deliver_five_seconds();
            (self.report)(InputEvent::Checked(Ok(InputAccess::Works)));
        }
    }
    fn look(&mut self) {}
    fn open(&mut self) {}
    fn close(&mut self) {
        (self.report)(InputEvent::Closed { overloads: 0 });
    }
}

/// An owner who answers after many looks. Before each look, five more seconds were recorded.
struct SlowOwner {
    source: Rc<RefCell<Option<Source>>>,
    looks: u32,
}

impl Read for SlowOwner {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.looks == 0 {
            buffer[0] = b'\n';
            return Ok(1);
        }
        self.looks -= 1;
        if let Some(source) = &*self.source.borrow() {
            source.deliver_five_seconds();
        }
        Ok(0)
    }
}

#[test]
fn a_long_wait_for_the_owner_loses_no_audio() {
    let (source, recording) = Source::open();
    let owner = SlowOwner {
        source: Rc::new(RefCell::new(Some(source))),
        looks: 8,
    };
    let mut watch = Watch::new(std::process::id(), BufReader::new(owner));
    watch.record(recording);
    watch.tick().unwrap();
    assert_eq!(watch.line(), Ok(String::new()));
    let heard = watch.heard();
    assert_eq!(heard.frames, 8 * FIVE_SECONDS as u64);
    assert_eq!(heard.gaps, []);
}

#[test]
fn checks_during_a_recording_lose_no_audio() {
    let (source, recording) = Source::open();
    let mut watch = Watch::new(std::process::id(), io::empty());
    watch.record(recording);
    watch.tick().unwrap();
    for _ in 0..8 {
        let check = |report| -> Box<dyn CaptureInput> {
            Box::new(Stub {
                report,
                on_check: Some(source.clone()),
            })
        };
        let checked = watch.check(check).unwrap();
        assert_eq!(checked.answer, Some(Ok(InputAccess::Works)));
    }
    let heard = watch.heard();
    assert_eq!(heard.frames, 8 * FIVE_SECONDS as u64);
    assert_eq!(heard.gaps, []);
}

/// The number of a process that has ended.
fn ended_process() -> u32 {
    let mut process = Command::new("/usr/bin/true").spawn().unwrap();
    process.wait().unwrap();
    process.id()
}

/// An input that answers nothing, so that every wait for it would go on.
fn silent(_: Report) -> Box<dyn CaptureInput> {
    struct Silent;
    impl CaptureInput for Silent {
        fn check(&mut self) {}
        fn look(&mut self) {}
        fn open(&mut self) {}
        fn close(&mut self) {}
    }
    Box::new(Silent)
}

#[test]
fn every_wait_ends_when_the_script_is_gone() {
    let mut watch = Watch::new(ended_process(), io::empty());
    let long = Duration::from_secs(600);
    let start = Instant::now();
    assert_eq!(watch.line(), Err(CallerGone));
    assert_eq!(watch.listen(long).err(), Some(CallerGone));
    assert_eq!(watch.check(silent).err(), Some(CallerGone));
    assert_eq!(watch.has_access(silent), Err(CallerGone));
    assert_eq!(watch.ask(|| {}), Err(CallerGone));
    assert_eq!(watch.close(Recording::new(silent)), Err(CallerGone));
    watch.record(Recording::new(silent));
    assert_eq!(watch.stop(), Err(CallerGone));
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_wait_notices_a_script_that_is_killed_meanwhile() {
    let mut script = Command::new("/bin/sleep").arg("600").spawn().unwrap();
    let mut watch = Watch::new(script.id(), io::empty());
    assert!(watch.listen(4 * TICK).is_ok());
    let killer = thread::spawn(move || {
        thread::sleep(4 * TICK);
        script.kill().unwrap();
        script.wait().unwrap();
    });
    assert_eq!(watch.line(), Err(CallerGone));
    killer.join().unwrap();
}

#[test]
fn the_helper_stops_with_the_session_and_with_the_script() {
    let (sender, commands) = channel();
    sender.send("tone".to_owned()).unwrap();
    follow(&commands, ended_process(), |_| panic!("the script is gone"));

    let mut script = Command::new("/bin/sleep").arg("600").spawn().unwrap();
    let mut played = Vec::new();
    let number = script.id();
    follow(&commands, number, |command| {
        played.push(command.to_owned());
        if played.len() == 3 {
            script.kill().unwrap();
            while !matches!(script.try_wait(), Ok(Some(_))) {
                thread::yield_now();
            }
        }
    });
    script.wait().unwrap();
    assert_eq!(played, ["tone"; 3]);

    drop(sender);
    follow(&commands, std::process::id(), |_| {
        panic!("the session is gone")
    });
}

#[test]
fn numbers_that_name_no_process_are_not_running() {
    assert!(is_running(std::process::id()));
    // Belongs to the system, so this process may not send it anything.
    assert!(is_running(1));
    for number in [0, u32::MAX, ended_process()] {
        assert!(!is_running(number), "{number}");
    }
}

/// What the owner typed, which grows while the session reads it.
#[derive(Clone, Default)]
struct Typed(Rc<RefCell<Vec<u8>>>);

impl Read for Typed {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut typed = self.0.borrow_mut();
        let length = buffer.len().min(typed.len());
        buffer[..length].copy_from_slice(&typed[..length]);
        typed.drain(..length);
        Ok(length)
    }
}

#[test]
fn what_was_typed_before_a_question_is_no_answer() {
    let typed = Typed::default();
    let mut watch = Watch::new(
        std::process::id(),
        BufReader::with_capacity(4, typed.clone()),
    );
    let owner = |text: &str| typed.0.borrow_mut().extend(text.as_bytes());
    owner("first\nrest");
    assert_eq!(watch.ask(|| owner("y\nz\n")), Ok("y".into()));
    // Both what the reader holds already and what it does not are thrown away.
    owner("\n\n");
    assert_eq!(watch.ask(|| owner("s\n")), Ok("s".into()));
}

/// An input whose check gives this answer, after it has perhaps asked for access.
fn answering(
    answer: Option<InputAccess>,
    needs_access: bool,
) -> impl Fn(Report) -> Box<dyn CaptureInput> {
    struct Answering(Report, Option<InputAccess>, bool);
    impl CaptureInput for Answering {
        fn check(&mut self) {
            if self.2 {
                (self.0)(InputEvent::NeedsAccess);
            }
            if let Some(access) = self.1 {
                (self.0)(InputEvent::Checked(Ok(access)));
            }
        }
        fn look(&mut self) {}
        fn open(&mut self) {}
        fn close(&mut self) {
            (self.0)(InputEvent::Closed { overloads: 0 });
        }
    }
    move |report| Box::new(Answering(report, answer, needs_access))
}

#[test]
fn only_a_check_that_heard_the_signal_proves_access() {
    let mut watch = Watch::new(std::process::id(), io::empty());
    let mut proves = |answer| watch.has_access(answering(answer, false)).unwrap();
    assert!(proves(Some(InputAccess::Works)));
    assert!(!proves(Some(InputAccess::Unknown)));
}

#[test]
fn a_check_without_an_answer_waits_until_zeros_would_count() {
    let mut watch = Watch::new(std::process::id(), io::empty());
    for (needs_access, limit) in [(true, CHECK_LIMIT), (false, Duration::from_secs(7))] {
        let checked = watch.check(answering(None, needs_access)).unwrap();
        assert_eq!(
            (checked.answer, checked.needed_access),
            (None, needs_access)
        );
        assert!(checked.time > limit, "{checked:?}");
        assert!(
            checked.time < limit + Duration::from_millis(1_500),
            "{checked:?}"
        );
    }
}
