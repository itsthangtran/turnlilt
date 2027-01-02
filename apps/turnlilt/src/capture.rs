//! The inputs and the speech engine that the core uses.

use std::env;
use std::ops::Deref;
use std::path::Path;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

#[cfg(not(test))]
use turnlilt_answer::{AnswerWorker, Surroundings};
use turnlilt_caption::CaptionWorker;
use turnlilt_capture_macos::{Report, Script};
use turnlilt_core::answers::Answerer;
use turnlilt_core::audio::{CaptureInput, InputEvent, InputProblem};
use turnlilt_core::caption::Translate;
use turnlilt_core::session::Source;
use turnlilt_core::speech::{SPEECH_DEADLINE, Speech};
use turnlilt_core::{Core, CoreError, Platform};
use turnlilt_speech::{EngineProcess, SpeechWorker};

use crate::launch::{LaunchOptions, Sound};
use crate::sample::Outages;
use crate::sample_answers::SampleAnswerer;
use crate::sample_speech::SampleSpeech;
use crate::sample_translation::SampleTranslator;

/// The programs in the app bundle that turn speech into text and translate it. One of each for all
/// meetings. Neither runs before a meeting asks for it, and a missing helper or model shows then.
#[derive(Default)]
pub struct Engines {
    /// `None` when it could not start.
    pub speech: Option<Arc<dyn Speech>>,
    /// `None` when it could not start.
    pub translator: Option<Arc<dyn Translate>>,
}

impl Engines {
    /// Those of the bundle that `program` is the app of.
    pub fn of(program: &Path) -> Self {
        let Some(contents) = program.parent().and_then(Path::parent) else {
            return Self::default();
        };
        let helper = |name| contents.join("Helpers").join(name);
        let models = |name| contents.join("Resources").join(name);
        let speech = EngineProcess::new(helper("turnlilt-speech-engine"), models("speech"));
        let captions = turnlilt_caption::EngineProcess::new(
            helper("turnlilt-caption-engine"),
            models("caption"),
        );
        Self {
            speech: (SpeechWorker::new(speech).ok()).map(|worker| Arc::new(worker) as _),
            translator: (CaptionWorker::new(captions).ok()).map(|worker| Arc::new(worker) as _),
        }
    }
}

struct NoInputs(Engines);

impl NoInputs {
    fn new() -> Self {
        let program = env::current_exe();
        Self(program.map_or_else(|_| Engines::default(), |program| Engines::of(&program)))
    }
}

impl Platform for NoInputs {
    fn input(&self, _: Source, report: Report) -> Box<dyn CaptureInput> {
        Box::new(NoInput(report))
    }

    fn now(&self) -> u64 {
        turnlilt_capture_macos::now()
    }

    fn speech(&self) -> Option<Arc<dyn Speech>> {
        self.0.speech.clone()
    }

    fn translator(&self) -> Option<Arc<dyn Translate>> {
        self.0.translator.clone()
    }
}

struct NoInput(Report);

impl CaptureInput for NoInput {
    fn check(&mut self) {
        (self.0)(InputEvent::Checked(Err(InputProblem::Unsupported)));
    }

    fn look(&mut self) {
        self.check();
    }

    fn open(&mut self) {}

    fn close(&mut self) {}
}

#[cfg(not(test))]
struct Mac {
    engines: NoInputs,
    answerer: Option<Arc<dyn Answerer>>,
}

#[cfg(not(test))]
fn claude() -> Option<Arc<dyn Answerer>> {
    let surroundings = Surroundings::of_this_mac()?;
    let folder_without_backups = env::temp_dir().join("turnlilt-answers");
    let worker = AnswerWorker::new(folder_without_backups, surroundings).ok()?;
    Some(Arc::new(worker))
}

#[cfg(not(test))]
impl Platform for Mac {
    fn input(&self, source: Source, report: Report) -> Box<dyn CaptureInput> {
        match source {
            Source::Microphone => turnlilt_capture_macos::microphone(report),
            Source::SystemAudio => turnlilt_capture_macos::system_audio(report),
        }
    }

    fn now(&self) -> u64 {
        self.engines.now()
    }

    fn speech(&self) -> Option<Arc<dyn Speech>> {
        self.engines.speech()
    }

    fn translator(&self) -> Option<Arc<dyn Translate>> {
        self.engines.translator()
    }

    fn answerer(&self) -> Option<Arc<dyn Answerer>> {
        self.answerer.clone()
    }
}

#[cfg(not(test))]
fn real_inputs() -> Arc<dyn Platform> {
    Arc::new(Mac {
        engines: NoInputs::new(),
        answerer: claude(),
    })
}

#[cfg(test)]
fn real_inputs() -> Arc<dyn Platform> {
    panic!("a test asked for the real inputs")
}

struct MadeUp {
    outages: Outages,
}

impl Platform for MadeUp {
    fn input(&self, source: Source, report: Report) -> Box<dyn CaptureInput> {
        let tone = match source {
            Source::Microphone => 440.0,
            Source::SystemAudio => 330.0,
        };
        let script = Script {
            tone: Some(tone),
            ..Script::default()
        };
        turnlilt_capture_macos::synthetic(script, report)
    }

    fn now(&self) -> u64 {
        turnlilt_capture_macos::now()
    }

    fn speech(&self) -> Option<Arc<dyn Speech>> {
        Some(Arc::new(SampleSpeech::new(self.outages.speech.clone())))
    }

    fn translator(&self) -> Option<Arc<dyn Translate>> {
        let outage = self.outages.translation.clone();
        Some(Arc::new(SampleTranslator::new(outage)))
    }

    fn answerer(&self) -> Option<Arc<dyn Answerer>> {
        Some(Arc::new(SampleAnswerer::default()))
    }
}

/// The core of the open profile. It always quits before it is dropped, so that a recording ends as a
/// complete meeting, whatever ends the app.
pub struct OpenCore(Arc<Core>);

impl OpenCore {
    /// For what lives no longer than the app.
    pub fn share(&self) -> Arc<Core> {
        Arc::clone(&self.0)
    }
}

impl From<Core> for OpenCore {
    fn from(core: Core) -> Self {
        Self(Arc::new(core))
    }
}

impl Deref for OpenCore {
    type Target = Core;

    fn deref(&self) -> &Core {
        &self.0
    }
}

impl Drop for OpenCore {
    fn drop(&mut self) {
        self.quit();
        may_exit_within(self, LONGEST_END);
    }
}

const LONGEST_END: Duration = Duration::from_secs(12);
const _: () = assert!(LONGEST_END.as_secs() > SPEECH_DEADLINE.as_secs());

fn may_exit_within(core: &Core, limit: Duration) -> bool {
    let (changed, changes) = mpsc::channel();
    let _subscription = core.on_change(move || {
        let _ = changed.send(());
    });
    let end = Instant::now() + limit;
    loop {
        if core.state().may_exit {
            return true;
        }
        let left = end.saturating_duration_since(Instant::now());
        if changes.recv_timeout(left).is_err() {
            return false;
        }
    }
}

/// Waits for the disk. `outages` stop the made-up engines of a sample meeting.
pub fn open_core(options: &LaunchOptions, outages: Outages) -> Result<OpenCore, CoreError> {
    let platform: Arc<dyn Platform> = match options.sound {
        Sound::Real => real_inputs(),
        Sound::MadeUp => Arc::new(MadeUp { outages }),
        Sound::None => Arc::new(NoInputs::new()),
    };
    Core::open_with(&options.profile, platform).map(OpenCore::from)
}

#[cfg(test)]
mod tests {
    use turnlilt_core::State;
    use turnlilt_core::caption::{TranslationEvent, Unavailable};
    use turnlilt_core::session::{OutcomeKind, Phase};

    use super::*;
    use crate::sample;

    #[test]
    fn the_end_of_the_app_does_not_wait_forever() {
        let profile = tempfile::tempdir().unwrap();
        let core = Core::open(profile.path()).unwrap();
        let limit = Duration::from_millis(50);
        assert!(!may_exit_within(&core, limit), "nobody told it to quit");
        core.quit();
        assert!(may_exit_within(&core, LONGEST_END));
    }

    #[test]
    #[should_panic(expected = "a test asked for the real inputs")]
    fn a_test_cannot_have_the_real_inputs() {
        let profile = tempfile::tempdir().unwrap();
        let options = LaunchOptions {
            profile: profile.path().to_owned(),
            sound: Sound::Real,
        };
        let _ = open_core(&options, Outages::default());
    }

    #[test]
    fn an_app_without_the_caption_model_says_so() {
        let bundle = tempfile::tempdir().unwrap();
        let engines = Engines::of(&bundle.path().join("Contents/MacOS/Turnlilt"));
        let (said, events) = mpsc::channel();
        let translator = engines.translator.unwrap();
        translator.prepare(Box::new(move |event| drop(said.send(event))));
        let missing = TranslationEvent::Unavailable(Unavailable::NoModel);
        assert_eq!(events.recv_timeout(Duration::from_secs(5)), Ok(missing));
    }

    #[test]
    fn a_sample_meeting_records_switches_and_is_saved() {
        let profile = tempfile::tempdir().unwrap();
        let options = LaunchOptions {
            profile: profile.path().to_owned(),
            sound: Sound::MadeUp,
        };
        let core = open_core(&options, Outages::default()).unwrap();
        let (changed, changes) = mpsc::channel();
        let _subscription = core.on_change(move || {
            let _ = changed.send(());
        });
        let until = |reached: &dyn Fn(&State) -> bool| {
            while !reached(&core.state()) {
                let change = changes.recv_timeout(Duration::from_secs(20));
                change.unwrap_or_else(|_| panic!("stuck in {:?}", core.state().meeting));
            }
            core.state()
        };
        let records = |title: &str, state: &State| {
            let meeting = state.meeting.meeting.as_ref();
            state.meeting.phase == Phase::Recording
                && meeting.is_some_and(|meeting| meeting.title.as_str() == title)
        };

        core.start_meeting(sample::setup());
        let first = until(&|state| records("Weekly Sync", state));
        assert!(
            first.meeting.indicator,
            "an open input shows in the menu bar"
        );
        let to = sample::destination(Some("Weekly Sync"));
        core.switch_meeting(first.meeting.generation, to);
        until(&|state| records("Design Review", state));
        core.stop_meeting();
        let ended = until(&|state| state.meeting.outcome.is_some() && state.meeting.can_start);
        let outcome = ended.meeting.outcome.as_ref().unwrap();
        assert_eq!(outcome.title.as_str(), "Design Review");
        assert_eq!(outcome.kind, OutcomeKind::Saved);
        assert!(!ended.meeting.indicator);
    }
}
