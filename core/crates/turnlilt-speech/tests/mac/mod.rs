//! The core with its store and threads, a [`SpeechWorker`] behind [`Platform::speech`] and inputs that
//! play samples at the speed of the clock.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use turnlilt_core::audio::{
    CaptureInput, InputAccess, InputEvent, Producer, Push, Report, audio_port,
};
use turnlilt_core::notes::SessionState;
use turnlilt_core::session::{Inputs, MeetingSetup, OutcomeKind, Phase, Source};
use turnlilt_core::speech::{Speech, SpeechState};
use turnlilt_core::transcript::TranscriptView;
use turnlilt_core::{Core, Platform, State};
use turnlilt_speech::{Engine, SpeechWorker};

const PATIENCE: Duration = Duration::from_secs(30);

type Producers = Arc<Mutex<BTreeMap<Source, Producer>>>;

struct Mac {
    began: Instant,
    rate: u32,
    producers: Producers,
    speech: Arc<SpeechWorker>,
}

struct Input {
    source: Source,
    rate: u32,
    producers: Producers,
    report: Report,
}

impl Platform for Mac {
    fn input(&self, source: Source, report: Report) -> Box<dyn CaptureInput> {
        Box::new(Input {
            source,
            rate: self.rate,
            producers: Arc::clone(&self.producers),
            report,
        })
    }

    fn now(&self) -> u64 {
        nanos(self.began)
    }

    fn wall(&self) -> SystemTime {
        SystemTime::now()
    }

    fn speech(&self) -> Option<Arc<dyn Speech>> {
        Some(self.speech.clone())
    }
}

impl CaptureInput for Input {
    fn check(&mut self) {
        (self.report)(InputEvent::Checked(Ok(InputAccess::Works)));
    }

    fn look(&mut self) {
        self.check();
    }

    fn open(&mut self) {
        let (producer, consumer, gate) = audio_port(self.rate).unwrap();
        self.producers.lock().unwrap().insert(self.source, producer);
        let rate = self.rate;
        (self.report)(InputEvent::Opened {
            rate,
            consumer,
            gate,
        });
    }

    fn close(&mut self) {
        (self.report)(InputEvent::Closed { overloads: 0 });
    }
}

fn nanos(began: Instant) -> u64 {
    // Never zero, because the first batch began before it arrived.
    u64::try_from(began.elapsed().as_nanos()).unwrap() + 1_000_000_000
}

pub struct Meeting {
    pub core: Core,
    began: Instant,
    rate: u32,
    producers: Producers,
}

impl Meeting {
    pub fn open(profile: &Path, rate: u32, engine: impl Engine + 'static) -> Self {
        let began = Instant::now();
        let producers = Producers::default();
        let platform = Mac {
            began,
            rate,
            producers: Arc::clone(&producers),
            speech: Arc::new(SpeechWorker::new(engine).unwrap()),
        };
        let core = Core::open_with(profile, Arc::new(platform)).unwrap();
        let meeting = Self {
            core,
            began,
            rate,
            producers,
        };
        meeting.core.meeting_offered();
        meeting.until("ready", |s| s.speech == SpeechState::Ready);
        meeting
    }

    pub fn start(&self) {
        self.core.start_meeting(MeetingSetup {
            title: "Weekly Sync".into(),
            inputs: Inputs::Both,
        });
        self.until("recording", |s| s.meeting.phase == Phase::Recording);
    }

    #[track_caller]
    pub fn until(&self, what: &str, reached: impl Fn(&State) -> bool) -> Arc<State> {
        let limit = Instant::now() + PATIENCE;
        loop {
            let state = self.core.state();
            if reached(&state) {
                return state;
            }
            assert!(Instant::now() < limit, "never {what}: {state:?}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Plays both sources from their frame `at`, a tenth of a second at a time.
    pub fn play(&self, at: &mut usize, mic: &[f32], system: &[f32]) {
        let batch = self.rate as usize / 10;
        for (mic, system) in mic.chunks(batch).zip(system.chunks(batch)) {
            thread::sleep(Duration::from_millis(100));
            let mut producers = self.producers.lock().unwrap();
            for (source, samples) in [(Source::Microphone, mic), (Source::SystemAudio, system)] {
                let time = nanos(self.began) - 100_000_000;
                let producer = producers.get_mut(&source).unwrap();
                let push = producer.push(samples.iter().copied(), *at as u64, time);
                assert_eq!(push, Push::Accepted);
            }
            *at += mic.len();
        }
    }

    /// Stops and returns the time until the outcome, and what is stored.
    pub fn stop(&self) -> (OutcomeKind, Duration, SessionState, TranscriptView) {
        let stopped = Instant::now();
        self.core.stop_meeting();
        let state = self.until("saved", |s| {
            s.meeting.phase == Phase::Idle && s.meeting.outcome.is_some()
        });
        let took = stopped.elapsed();
        let outcome = state.meeting.outcome.as_ref().unwrap();
        let mut note = self.core.note(&outcome.saved.note).unwrap();
        let stored = note.summary.sessions[0].state;
        (outcome.kind, took, stored, note.transcripts.remove(0))
    }
}

pub fn seconds(ns: i64) -> f64 {
    ns as f64 / 1e9
}
