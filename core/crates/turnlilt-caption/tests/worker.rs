use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use turnlilt_caption::{CaptionWorker, Engine, Failure, Limit};
use turnlilt_core::UserText;
use turnlilt_core::caption::{
    LineId, Translate, TranslationEvent, TranslationRequest, Unavailable,
};
use turnlilt_core::session::{Generation, Source};
use turnlilt_core::transcript::SegmentId;

use TranslationEvent::{Failed, Partial, Ready, Skipped, Translated};

const SOON: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Seen {
    first_loads_that_crash: usize,
    loads: usize,
    releases: usize,
    messages: Vec<String>,
    left_of_load_limit: Duration,
    left_of_call_limit: Duration,
}

struct EngineThatObeysTheFirstWord {
    seen: Arc<Mutex<Seen>>,
    model: bool,
    gate: Receiver<()>,
    entered: Sender<()>,
    crashed: bool,
}

impl Engine for EngineThatObeysTheFirstWord {
    fn load(&mut self, limit: &Limit) -> Result<(), Unavailable> {
        if !self.model {
            return Err(Unavailable::NoModel);
        }
        let mut seen = self.seen.lock().unwrap();
        seen.loads += 1;
        seen.left_of_load_limit = limit.left();
        if seen.loads <= seen.first_loads_that_crash {
            return Err(Unavailable::NotWorking);
        }
        Ok(())
    }

    fn answer(
        &mut self,
        system: &str,
        user: &str,
        limit: &Limit,
        so_far: &mut dyn FnMut(&str),
    ) -> Result<UserText, Failure> {
        assert!(system.starts_with("You write Vietnamese captions"));
        let line = user.rsplit_once("\nLINE: ").unwrap().1.to_owned();
        let mut seen = self.seen.lock().unwrap();
        seen.messages.push(user.to_owned());
        seen.left_of_call_limit = limit.left();
        drop(seen);
        let first = line.split(' ').next().unwrap();
        if first.starts_with("stream") {
            let answer = format!("VI: VI {line}");
            for (end, _) in answer.char_indices() {
                so_far(&answer[..end]);
                if first == "stream-wait" && answer[..end].ends_with("two ") {
                    let _ = self.entered.send(());
                    self.gate.recv_timeout(SOON).unwrap();
                }
            }
        }
        match first {
            "stream-crash" if !self.crashed => {
                self.crashed = true;
                return Err(Failure::Lost);
            }
            "stream-refuse" => return Err(Failure::Refused),
            "wait" => {
                let _ = self.entered.send(());
                self.gate.recv_timeout(SOON).unwrap();
            }
            "crash-once" if !self.crashed => {
                self.crashed = true;
                return Err(Failure::Lost);
            }
            "refuse" => return Err(Failure::Refused),
            "say-nothing" => return Ok("VI: ".into()),
            "crash-always" => return Err(Failure::Lost),
            "hang" => {
                let _ = self.entered.send(());
                while !limit.left().is_zero() {
                    thread::sleep(Duration::from_millis(10));
                }
                return Err(Failure::Lost);
            }
            _ => {}
        }
        Ok(format!("VI {line}").into())
    }

    fn release(&mut self) {
        self.seen.lock().unwrap().releases += 1;
    }
}

struct Captions {
    worker: CaptionWorker,
    events: Receiver<TranslationEvent>,
    sink: Sender<TranslationEvent>,
    seen: Arc<Mutex<Seen>>,
    open: Sender<()>,
    entered: Receiver<()>,
}

impl Captions {
    fn new(model: bool) -> Self {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let (open, gate) = mpsc::channel();
        let (entered, has_entered) = mpsc::channel();
        let worker = CaptionWorker::new(EngineThatObeysTheFirstWord {
            seen: Arc::clone(&seen),
            model,
            gate,
            entered,
            crashed: false,
        });
        let (sink, events) = mpsc::channel();
        Self {
            worker: worker.unwrap(),
            events,
            sink,
            seen,
            open,
            entered: has_entered,
        }
    }

    fn prepare(&self) -> TranslationEvent {
        let sink = self.sink.clone();
        self.worker.prepare(Box::new(move |event| {
            let _ = sink.send(event);
        }));
        self.next()
    }

    fn say(&self, segment: u64, text: &str) {
        self.worker.translate(TranslationRequest {
            line: line(segment),
            text: text.into(),
            context: vec![(Source::SystemAudio, "Before.".into())],
        });
    }

    fn next(&self) -> TranslationEvent {
        self.events.recv_timeout(SOON).expect("no event")
    }

    fn nothing_more(&self) {
        let event = self.events.recv_timeout(Duration::from_millis(200));
        assert!(event.is_err(), "{event:?}");
    }

    fn translated(segment: u64, text: &str) -> TranslationEvent {
        Translated {
            line: line(segment),
            text: format!("VI {text}").into(),
        }
    }
}

fn line(segment: u64) -> LineId {
    LineId {
        generation: Generation(1),
        source: Source::SystemAudio,
        segment: SegmentId(segment),
        sentence: 0,
    }
}

#[test]
fn a_line_is_translated_and_events_never_show_its_words() {
    let captions = Captions::new(true);
    assert_eq!(captions.prepare(), Ready);
    captions.say(1, "secret words");
    let event = captions.next();
    assert_eq!(event, Captions::translated(1, "secret words"));
    assert!(!format!("{event:?}").contains("secret"));
}

#[test]
fn only_the_newest_of_the_waiting_lines_is_translated() {
    let captions = Captions::new(true);
    assert_eq!(captions.prepare(), Ready);
    captions.say(1, "wait one");
    captions.entered.recv_timeout(SOON).unwrap();
    for segment in 2..=100 {
        captions.say(segment, "queued");
    }
    captions.open.send(()).unwrap();
    assert_eq!(captions.next(), Captions::translated(1, "wait one"));
    for segment in 2..=99 {
        assert_eq!(
            captions.next(),
            Skipped {
                line: line(segment)
            }
        );
    }
    assert_eq!(captions.next(), Captions::translated(100, "queued"));
    captions.nothing_more();
    let asked = captions.seen.lock().unwrap().messages.len();
    assert_eq!(asked, 3, "for the load, the first line and the newest");
}

#[test]
fn stop_during_a_call_drops_it_and_the_next_meeting_works_without_loading_again() {
    let captions = Captions::new(true);
    assert_eq!(captions.prepare(), Ready);
    captions.say(1, "wait one");
    captions.entered.recv_timeout(SOON).unwrap();
    captions.say(2, "waiting");
    captions.say(3, "waiting too");
    captions.worker.stop();
    captions.open.send(()).unwrap();
    captions.nothing_more();

    assert_eq!(captions.prepare(), Ready);
    captions.say(4, "again");
    assert_eq!(captions.next(), Captions::translated(4, "again"));
    let seen = captions.seen.lock().unwrap();
    assert_eq!((seen.loads, seen.releases), (1, 0));
}

#[test]
fn release_gives_the_memory_back_and_prepare_loads_again() {
    let captions = Captions::new(true);
    for meeting in 1..=2 {
        assert_eq!(captions.prepare(), Ready);
        captions.say(meeting, "hello");
        assert_eq!(captions.next(), Captions::translated(meeting, "hello"));
        captions.worker.release();
        captions.nothing_more();
        captions.say(9, "dropped without prepare");
        captions.nothing_more();
    }
    let seen = captions.seen.lock().unwrap();
    assert_eq!((seen.loads, seen.releases), (2, 2));
}

#[test]
fn release_ends_a_call_that_hangs() {
    let captions = Captions::new(true);
    assert_eq!(captions.prepare(), Ready);
    captions.say(1, "hang");
    captions.entered.recv_timeout(SOON).unwrap();
    let began = Instant::now();
    captions.worker.release();
    assert_eq!(captions.prepare(), Ready);
    assert!(began.elapsed() < Duration::from_secs(3));
    captions.say(2, "after");
    assert_eq!(captions.next(), Captions::translated(2, "after"));
}

#[test]
fn without_a_model_captions_are_unavailable_and_lines_fail() {
    let captions = Captions::new(false);
    let unavailable = TranslationEvent::Unavailable(Unavailable::NoModel);
    assert_eq!(captions.prepare(), unavailable);
    captions.say(1, "hello");
    assert_eq!(captions.next(), Failed { line: line(1) });
    captions.nothing_more();
}

#[test]
fn a_crash_costs_nothing_and_a_line_that_breaks_the_engine_costs_itself() {
    let captions = Captions::new(true);
    assert_eq!(captions.prepare(), Ready);
    captions.say(1, "crash-once");
    assert_eq!(captions.next(), Captions::translated(1, "crash-once"));
    let loads = captions.seen.lock().unwrap().loads;
    assert_eq!(loads, 2, "a lost engine is loaded again");

    let asked = captions.seen.lock().unwrap().messages.len();
    captions.say(2, "refuse");
    assert_eq!(captions.next(), Failed { line: line(2) });
    let asked_after = captions.seen.lock().unwrap().messages.len();
    assert_eq!(asked_after, asked + 1, "a refusal gets no second try");
    captions.say(3, "fine");
    assert_eq!(captions.next(), Captions::translated(3, "fine"));
}

#[test]
fn a_crash_while_loading_gets_a_second_try() {
    let captions = Captions::new(true);
    captions.seen.lock().unwrap().first_loads_that_crash = 1;
    assert_eq!(captions.prepare(), Ready);
    assert_eq!(captions.seen.lock().unwrap().loads, 2);
}

#[test]
fn an_answer_without_a_caption_fails_and_is_not_asked_for_again() {
    let captions = Captions::new(true);
    assert_eq!(captions.prepare(), Ready);
    let asked = captions.seen.lock().unwrap().messages.len();
    captions.say(1, "say-nothing");
    assert_eq!(captions.next(), Failed { line: line(1) });
    let asked_after = captions.seen.lock().unwrap().messages.len();
    assert_eq!(asked_after, asked + 1);
}

#[test]
fn two_failed_lines_say_that_translation_does_not_work_and_a_working_one_says_ready() {
    let captions = Captions::new(true);
    assert_eq!(captions.prepare(), Ready);
    captions.say(1, "refuse");
    assert_eq!(captions.next(), Failed { line: line(1) });
    captions.say(2, "refuse");
    let broken = TranslationEvent::Unavailable(Unavailable::NotWorking);
    assert_eq!(captions.next(), broken);
    assert_eq!(captions.next(), Failed { line: line(2) });
    captions.say(3, "fine");
    assert_eq!(captions.next(), Ready);
    assert_eq!(captions.next(), Captions::translated(3, "fine"));
}

#[test]
fn an_engine_that_keeps_crashing_waits_before_it_starts_again() {
    let captions = Captions::new(true);
    assert_eq!(captions.prepare(), Ready);
    captions.say(1, "crash-always");
    assert_eq!(captions.next(), Failed { line: line(1) });
    captions.say(2, "crash-always");
    let broken = TranslationEvent::Unavailable(Unavailable::NotWorking);
    assert_eq!(captions.next(), broken);
    assert_eq!(captions.next(), Failed { line: line(2) });
    let loads = captions.seen.lock().unwrap().loads;
    captions.say(3, "fine");
    assert_eq!(captions.next(), Failed { line: line(3) });
    assert_eq!(captions.seen.lock().unwrap().loads, loads);
    let new_meeting = captions.prepare();
    assert_eq!(new_meeting, Ready);
}

#[test]
fn an_empty_or_endless_line_is_not_sent_to_the_model() {
    let captions = Captions::new(true);
    assert_eq!(captions.prepare(), Ready);
    captions.say(1, "  ");
    assert_eq!(captions.next(), Failed { line: line(1) });
    captions.say(2, &"a".repeat(5000));
    assert_eq!(captions.next(), Failed { line: line(2) });
    assert_eq!(captions.seen.lock().unwrap().messages.len(), 1);
}

#[test]
fn a_load_may_take_minutes_and_a_line_only_seconds() {
    let captions = Captions::new(true);
    assert_eq!(captions.prepare(), Ready);
    captions.say(1, "hello");
    captions.next();
    let seen = captions.seen.lock().unwrap();
    assert!(
        seen.left_of_load_limit > Duration::from_secs(60),
        "{:?}",
        seen.left_of_load_limit
    );
    assert!(
        seen.left_of_call_limit <= Duration::from_secs(10),
        "{:?}",
        seen.left_of_call_limit
    );
}

#[test]
fn dropping_the_worker_ends_a_call_that_hangs_and_the_engine() {
    let captions = Captions::new(true);
    assert_eq!(captions.prepare(), Ready);
    captions.say(1, "hang");
    captions.entered.recv_timeout(SOON).unwrap();
    drop(captions.worker);
    let engine_dropped = Err(RecvTimeoutError::Disconnected);
    assert_eq!(captions.entered.recv_timeout(SOON), engine_dropped);
}

fn partial(segment: u64, text: &str) -> TranslationEvent {
    Partial {
        line: line(segment),
        text: text.into(),
    }
}

#[test]
fn a_caption_grows_by_whole_words_until_it_is_complete() {
    let captions = Captions::new(true);
    assert_eq!(captions.prepare(), Ready);
    captions.say(1, "stream one two");
    for text in ["VI", "VI stream", "VI stream one"] {
        assert_eq!(captions.next(), partial(1, text));
    }
    assert_eq!(captions.next(), Captions::translated(1, "stream one two"));
    captions.nothing_more();
}

#[test]
fn a_second_try_does_not_take_words_back_or_send_them_again() {
    let captions = Captions::new(true);
    assert_eq!(captions.prepare(), Ready);
    captions.say(1, "stream-crash x");
    assert_eq!(captions.next(), partial(1, "VI"));
    assert_eq!(captions.next(), partial(1, "VI stream-crash"));
    let done = Captions::translated(1, "stream-crash x");
    assert_eq!(captions.next(), done);
}

#[test]
fn an_answer_that_fails_after_words_ends_as_failed() {
    let captions = Captions::new(true);
    assert_eq!(captions.prepare(), Ready);
    captions.say(1, "stream-refuse x");
    assert_eq!(captions.next(), partial(1, "VI"));
    assert_eq!(captions.next(), partial(1, "VI stream-refuse"));
    assert_eq!(captions.next(), Failed { line: line(1) });
}

#[test]
fn no_word_of_a_line_comes_after_stop() {
    let captions = Captions::new(true);
    assert_eq!(captions.prepare(), Ready);
    captions.say(1, "stream-wait two three four");
    captions.entered.recv_timeout(SOON).unwrap();
    assert_eq!(captions.next(), partial(1, "VI"));
    assert_eq!(captions.next(), partial(1, "VI stream-wait"));
    assert_eq!(captions.next(), partial(1, "VI stream-wait two"));
    captions.worker.stop();
    captions.open.send(()).unwrap();
    captions.nothing_more();
}
