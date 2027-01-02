mod recorder;
mod saver;
mod words;

use std::collections::BTreeMap;
use std::mem;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use crate::answers::Answerer;
use crate::audio::{CaptureInput, Gate, InputEvent, InputProblem, Report};
use crate::caption::Translate;
use crate::captions::WholeTranslation;
use crate::media::AudioFile;
use crate::placement::Placement;
use crate::session::{
    Coordinator, DRAIN_DEADLINE, Effect, Event, Gates, Generation, MeetingState, OutcomeKind,
    Phase, Source,
};
use crate::speech::{Speech, SpeechState};
use crate::store::Store;
use crate::transcript::TranscriptView;
use crate::visibility::Visibility;
use crate::{CoreError, ErrorCode, PanelEvent, PanelState, Preferences, Wake, lock};
use recorder::{Recorder, Work};

const DROP_WAIT_AFTER_QUIT: Duration = Duration::from_secs(1);

/// What the core needs from the system it runs on. Every call returns at once.
pub trait Platform: Send + Sync {
    /// Creates one input for one session. The core opens it at most once and then drops it.
    fn input(&self, source: Source, report: Report) -> Box<dyn CaptureInput>;
    /// The present in nanoseconds, on the clock of [`Batch::host_time`](crate::audio::Batch).
    fn now(&self) -> u64;
    /// Turns speech into text. Asked for once, when the core opens. `None` when the engine or its
    /// model is missing.
    fn speech(&self) -> Option<Arc<dyn Speech>> {
        None
    }
    /// Translates finished lines. `None` when there is no translator.
    fn translator(&self) -> Option<Arc<dyn Translate>> {
        None
    }
    /// Answers questions about a project. `None` when nothing here can.
    fn answerer(&self) -> Option<Arc<dyn Answerer>> {
        None
    }
    /// The time of day.
    fn wall(&self) -> SystemTime {
        SystemTime::now()
    }
}

pub(crate) struct NoCapture(pub(crate) Instant);

impl Platform for NoCapture {
    fn input(&self, _: Source, report: Report) -> Box<dyn CaptureInput> {
        Box::new(Unsupported(report))
    }

    fn now(&self) -> u64 {
        nanos(self.0.elapsed())
    }
}

struct Unsupported(Report);

impl CaptureInput for Unsupported {
    fn check(&mut self) {
        (self.0)(InputEvent::Checked(Err(InputProblem::Unsupported)));
    }
    fn look(&mut self) {
        self.check();
    }

    fn open(&mut self) {}
    fn close(&mut self) {}
}

/// Everything that the clients show, taken at one moment.
#[derive(Debug, Clone, PartialEq)]
pub struct State {
    /// Increases with every change of any part.
    pub revision: u64,
    pub preferences: Preferences,
    /// Increases when [`crate::Core::notes`] or [`crate::Core::projects`] would answer otherwise, also
    /// when a meeting starts or ends.
    pub library_revision: u64,
    /// Increases when Vietnamese was stored, so that an open note can be read again.
    pub translations_revision: u64,
    pub meeting: MeetingState,
    /// What was said in `meeting` so far, from its first recorded moment until its outcome shows.
    /// Every final in it is stored by then, unless a write failed.
    pub transcript: Option<Arc<TranscriptView>>,
    /// If it does not work, say so before a meeting starts: it may get no transcript, and without
    /// Keep Audio nothing of it remains.
    pub speech: SpeechState,
    pub panel: PanelState,
    /// Meetings that an earlier run left unfinished and this launch repaired.
    pub recovered: Vec<Recovered>,
    /// Audio on the disk that no meeting shows: the store does not know it, saved nothing of its
    /// recording or knows far less than the file holds. Oldest first. What the store does not know
    /// stays until the user decides. The rest expires like other kept audio.
    pub kept_audio: Vec<KeptAudio>,
    /// Kept audio that is past its time and could not be deleted yet. Tried again every hour.
    pub undeleted_audio: usize,
    /// Entries in the media folder that this launch could not read, delete or recognize. The next
    /// launch tries again.
    pub media_problems: usize,
    /// The core broke. Nothing records any more, and only a new launch can record again. It recovers
    /// what was saved. Every input was told to close. One may still be on while the indicator is.
    pub broken: bool,
    /// After [`crate::Core::quit`]: drop the core and end the process.
    pub may_exit: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recovered {
    /// Never [`OutcomeKind::Saved`] or [`OutcomeKind::WordsMissing`].
    pub kind: OutcomeKind,
    /// Everything up to here is saved.
    pub length: Duration,
}

/// The audio files of one recording that has no complete entry in the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeptAudio {
    /// When its newest file last changed, which is when the recording ended or was cut off. `None`
    /// when the system does not say.
    pub last_written: Option<SystemTime>,
    pub bytes: u64,
}

fn kept_audio_per_recording(files: &[AudioFile]) -> Vec<KeptAudio> {
    let mut recordings = BTreeMap::<String, KeptAudio>::new();
    for file in files {
        let session = file.name.split('-').next().unwrap_or_default();
        let kept = recordings.entry(session.to_owned()).or_insert(KeptAudio {
            last_written: None,
            bytes: 0,
        });
        kept.last_written = kept.last_written.max(file.modified);
        kept.bytes += file.bytes;
    }
    let mut kept: Vec<_> = recordings.into_values().collect();
    kept.sort_by_key(|kept| kept.last_written);
    kept
}

pub(crate) struct Panel {
    pub(crate) visibility: Visibility,
    pub(crate) placement: Placement,
}

pub(crate) struct Shared {
    platform: Arc<dyn Platform>,
    speech: Option<Arc<dyn Speech>>,
    machine: Mutex<Machine>,
    pub(crate) panel: Mutex<Panel>,
    state: Mutex<Arc<State>>,
    work: Sender<Work>,
    wake: Wake,
    commits_ended: AtomicU64,
    level_bits: AtomicU32,
}

const NO_LEVEL: f32 = -1.0;

struct Machine {
    coordinator: Coordinator,
    gates: RingGates,
    quits: bool,
    broken: bool,
}

struct RingGates {
    gates: BTreeMap<(Generation, Source), Gate>,
    began: (Generation, u64),
    platform: Arc<dyn Platform>,
}

impl Gates for RingGates {
    fn open(&mut self, generation: Generation, source: Source) {
        if self.began.0 != generation {
            self.began = (generation, self.platform.now());
        }
        if let Some(gate) = self.gates.get(&(generation, source)) {
            gate.open();
        }
    }

    fn close(&mut self, generation: Generation, source: Source) -> u64 {
        let gate = self.gates.remove(&(generation, source));
        gate.map_or(0, |gate| gate.close().accepted)
    }
}

impl Shared {
    pub(crate) fn apply(&self, event: Event) {
        let mut machine = lock(&self.machine);
        machine.quits |= event == Event::Quit;
        if machine.broken {
            if machine.quits {
                self.change(|state| state.may_exit = true);
            }
            return;
        }
        let Machine {
            coordinator, gates, ..
        } = &mut *machine;
        let effects = coordinator.apply(event, self.platform.wall(), gates);
        let (mut meeting, mut panel, mut may_exit) = (None, None, false);
        for effect in effects {
            match effect {
                Effect::Panel(event) => {
                    panel = Some(lock(&self.panel).visibility.apply(event));
                }
                Effect::Publish(state) => {
                    if state.phase == Phase::Idle {
                        let _ = self.work.send(Work::Idle);
                    }
                    meeting = Some(state);
                }
                Effect::ReadyToQuit => may_exit = true,
                Effect::EndCommits { generation } => {
                    self.commits_ended
                        .fetch_max(generation.0, Ordering::Release);
                }
                effect => drop(self.work.send(Work::Effect(effect))),
            }
        }
        if meeting.is_some() || panel.is_some() || may_exit {
            self.change(|state| {
                if let Some(meeting) = meeting {
                    state.meeting = *meeting;
                    if !state.records() {
                        state.transcript = None;
                    }
                }
                if let Some(panel) = panel {
                    state.show_panel(panel);
                }
                state.may_exit |= may_exit;
            });
        }
    }

    fn broke(&self, may_be_open: bool) {
        let mut machine = lock(&self.machine);
        machine.broken = true;
        for gate in mem::take(&mut machine.gates.gates).into_values() {
            gate.close();
        }
        self.set_level(NO_LEVEL);
        let may_exit = machine.quits;
        self.change(|state| {
            let meeting = &mut state.meeting;
            meeting.revision += 1;
            meeting.phase = Phase::Idle;
            meeting.meeting = None;
            meeting.inputs = Vec::new();
            meeting.indicator = may_be_open;
            meeting.can_start = false;
            meeting.silent_since = None;
            meeting.problem = None;
            meeting.switch = None;
            state.transcript = None;
            state.broken = true;
            state.may_exit |= may_exit;
        });
    }

    pub(crate) fn panel_event(&self, event: PanelEvent) -> PanelState {
        let mut panel = lock(&self.panel);
        let before = panel.visibility.state();
        let after = panel.visibility.apply(event);
        if after != before {
            self.change(|state| state.show_panel(after));
        }
        after
    }

    pub(crate) fn translator(&self) -> Option<Arc<dyn Translate>> {
        self.platform.translator()
    }

    pub(crate) fn answerer(&self) -> Option<Arc<dyn Answerer>> {
        self.platform.answerer()
    }

    pub(crate) fn state(&self) -> Arc<State> {
        Arc::clone(&lock(&self.state))
    }

    pub(crate) fn change(&self, change: impl FnOnce(&mut State)) {
        let mut state = lock(&self.state);
        let changed = Arc::make_mut(&mut state);
        change(changed);
        changed.revision += 1;
        drop(state);
        self.wake.queue();
    }

    pub(crate) fn level(&self) -> Option<f32> {
        let level = f32::from_bits(self.level_bits.load(Ordering::Relaxed));
        (level >= 0.0).then_some(level)
    }

    fn set_level(&self, level: f32) {
        self.level_bits.store(level.to_bits(), Ordering::Relaxed);
    }

    pub(crate) fn offered(&self, offered: bool) {
        let _ = self.work.send(Work::Offered(offered));
    }

    pub(crate) fn keep_translations(&self, whole: Vec<WholeTranslation>) {
        let _ = self.work.send(Work::Translations(whole));
    }

    pub(crate) fn library_changed(&self) {
        self.change(|state| state.library_revision += 1);
    }

    pub(crate) fn woke(&self) {
        let _ = self.work.send(Work::Woke);
    }
}

impl State {
    fn records(&self) -> bool {
        matches!(self.meeting.phase, Phase::Recording | Phase::Stopping)
    }

    fn show_panel(&mut self, panel: PanelState) {
        if panel.revision > self.panel.revision {
            self.panel = panel;
        }
    }
}

pub(crate) struct Runtime {
    shared: Arc<Shared>,
    recorder: Option<JoinHandle<()>>,
    saver: Option<JoinHandle<()>>,
    saver_ends: Mutex<Receiver<()>>,
}

impl Runtime {
    pub(crate) fn start(
        platform: Arc<dyn Platform>,
        store: &Arc<Mutex<Store>>,
        wake: Wake,
    ) -> Result<Self, CoreError> {
        let (preferences, recovery) = {
            let mut store = lock(store);
            (store.preferences()?, store.take_recovery())
        };
        let recovered = recovery.sessions.iter().map(|session| Recovered {
            kind: session.outcome.into(),
            length: Duration::from_nanos(session.saved_ns.max(0).cast_unsigned()),
        });
        let panel = Panel {
            visibility: Visibility::default(),
            placement: Placement::new(preferences.placement.clone()),
        };
        let coordinator = Coordinator::new();
        let speech = platform.speech();
        let state = State {
            revision: 0,
            preferences,
            library_revision: 0,
            translations_revision: 0,
            meeting: coordinator.state().clone(),
            transcript: None,
            speech: match speech {
                Some(_) => SpeechState::Loading,
                None => SpeechState::NotWorking,
            },
            panel: panel.visibility.state(),
            recovered: recovered.collect(),
            kept_audio: kept_audio_per_recording(&recovery.unlisted),
            undeleted_audio: 0,
            media_problems: recovery.media_problems.len(),
            broken: false,
            may_exit: false,
        };
        let (work, received) = mpsc::channel();
        let shared = Arc::new(Shared {
            machine: Mutex::new(Machine {
                coordinator,
                gates: RingGates {
                    gates: BTreeMap::new(),
                    began: (Generation(0), 0),
                    platform: Arc::clone(&platform),
                },
                quits: false,
                broken: false,
            }),
            platform,
            speech,
            panel: Mutex::new(panel),
            state: Mutex::new(Arc::new(state)),
            work,
            wake,
            commits_ended: AtomicU64::new(0),
            level_bits: AtomicU32::new(NO_LEVEL.to_bits()),
        });
        let (jobs, queue) = mpsc::channel();
        let (running, saver_ends) = mpsc::channel::<()>();
        let saver = spawn("turnlilt-store", {
            let (shared, store) = (Arc::clone(&shared), Arc::clone(store));
            move || {
                let _running = running;
                let run = || saver::run(&shared, &store, &queue, recovery.unlisted);
                if catch_unwind(AssertUnwindSafe(run)).is_err() {
                    let _ = shared.work.send(Work::StoreBroke);
                }
            }
        })?;
        let recorder = spawn("turnlilt-session", {
            let shared = Arc::clone(&shared);
            move || {
                let mut recorder = Recorder::new(Arc::clone(&shared), jobs);
                let run = || recorder.run(&received);
                if !catch_unwind(AssertUnwindSafe(run)).unwrap_or(false) {
                    let open = recorder.give_up();
                    shared.broke(!open.is_empty());
                    recorder::wait_for_closed(&shared, open, &received);
                }
            }
        })?;
        Ok(Self {
            shared,
            recorder: Some(recorder),
            saver: Some(saver),
            saver_ends: Mutex::new(saver_ends),
        })
    }

    pub(crate) fn shared(&self) -> &Shared {
        &self.shared
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        let _ = self.shared.work.send(Work::End);
        if let Some(recorder) = self.recorder.take() {
            let _ = recorder.join();
        }
        let wait = if self.shared.state().may_exit {
            DROP_WAIT_AFTER_QUIT
        } else {
            DRAIN_DEADLINE
        };
        let hangs = lock(&self.saver_ends).recv_timeout(wait) == Err(RecvTimeoutError::Timeout);
        if let Some(saver) = self.saver.take()
            && !hangs
        {
            let _ = saver.join();
        }
    }
}

fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> Result<JoinHandle<()>, CoreError> {
    thread::Builder::new()
        .name(name.into())
        .spawn(work)
        .map_err(|_| CoreError::new(ErrorCode::CoreUnavailable))
}

fn nanos(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests;
