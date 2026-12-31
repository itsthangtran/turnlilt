//! Runs the session coordinator with real inputs, a real store and real time.
//!
//! Three threads serve a core. The session thread owns the inputs, the timers and the reader of the
//! audio rings, and never waits for the disk. The store thread performs the session's store work in
//! order. The event thread wakes the clients.
//!
//! Lock order: store, machine, panel, state. No thread calls a client or an input while it holds
//! one of them.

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
use crate::{CoreError, ErrorCode, PanelEvent, PanelState, Preferences, lock};
use recorder::{Recorder, Work};

/// How long a core that was told to quit waits for the disk when it is dropped.
const LAST_WAIT: Duration = Duration::from_secs(1);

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
    /// The time of day.
    fn wall(&self) -> SystemTime {
        SystemTime::now()
    }
}

/// For an app that cannot record. Every Start is blocked.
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
    /// Increases when [`crate::Core::notes`] or [`crate::Core::folders`] would answer otherwise, also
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

/// One entry per recording, whose files share the part of their name before the source.
fn kept_audio(files: &[AudioFile]) -> Vec<KeptAudio> {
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

/// Shared by the core, its threads and the reports of its inputs.
pub(crate) struct Shared {
    platform: Arc<dyn Platform>,
    speech: Option<Arc<dyn Speech>>,
    machine: Mutex<Machine>,
    pub(crate) panel: Mutex<Panel>,
    state: Mutex<Arc<State>>,
    work: Sender<Work>,
    /// Wakes the clients.
    wake: Box<dyn Fn() + Send + Sync>,
    /// No commit of this session or an older one may begin.
    commits_ended: AtomicU64,
    /// The bits of the microphone level, or of `NO_LEVEL`.
    level: AtomicU32,
}

const NO_LEVEL: f32 = -1.0;

/// The coordinator with the gates that it closes in the same step.
struct Machine {
    coordinator: Coordinator,
    gates: RingGates,
    /// Quit was asked for.
    quits: bool,
    /// The coordinator is not used any more.
    broken: bool,
}

struct RingGates {
    gates: BTreeMap<(Generation, Source), Gate>,
    /// When the newest recording began. Its session clock counts from here.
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

    /// Frames count what the ring accepted, so the offset is also the position in the kept audio.
    fn close(&mut self, generation: Generation, source: Source) -> u64 {
        let gate = self.gates.remove(&(generation, source));
        gate.map_or(0, |gate| gate.close().accepted)
    }
}

impl Shared {
    /// Applies one event. Never waits for the disk, a device or a client. When it returns, the
    /// state shows the result and every gate that had to close is closed.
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
        // Queued under the lock, so that their order matches the order of the states.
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
                // The receiver is gone only while the core is dropped.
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

    /// One of the threads broke. Says so, because nothing else would.
    /// The panel stays as it is, so that the user can read it.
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

    pub(crate) fn state(&self) -> Arc<State> {
        Arc::clone(&lock(&self.state))
    }

    pub(crate) fn change(&self, change: impl FnOnce(&mut State)) {
        let mut state = lock(&self.state);
        let changed = Arc::make_mut(&mut state);
        change(changed);
        changed.revision += 1;
        drop(state);
        (self.wake)();
    }

    pub(crate) fn level(&self) -> Option<f32> {
        let level = f32::from_bits(self.level.load(Ordering::Relaxed));
        (level >= 0.0).then_some(level)
    }

    fn set_level(&self, level: f32) {
        self.level.store(level.to_bits(), Ordering::Relaxed);
    }

    /// A meeting is offered to the user, or not any more.
    pub(crate) fn offered(&self, offered: bool) {
        let _ = self.work.send(Work::Offered(offered));
    }

    /// Queued behind the work of the meeting. Never waits.
    pub(crate) fn keep_translations(&self, whole: Vec<WholeTranslation>) {
        let _ = self.work.send(Work::Translations(whole));
    }

    pub(crate) fn library_changed(&self) {
        self.change(|state| state.library_revision += 1);
    }

    /// Checks timers and due audio again, because the clocks may have moved.
    pub(crate) fn woke(&self) {
        let _ = self.work.send(Work::Woke);
    }
}

impl State {
    fn records(&self) -> bool {
        matches!(self.meeting.phase, Phase::Recording | Phase::Stopping)
    }

    /// A session event can wait for the state while a newer panel event is already in it.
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
    /// Disconnects when the store thread ends. In a mutex only to be `Sync`.
    saver_ends: Mutex<Receiver<()>>,
}

impl Runtime {
    /// `wake` is called after every change of the state, with a lock held. It must only queue.
    pub(crate) fn start(
        platform: Arc<dyn Platform>,
        store: &Arc<Mutex<Store>>,
        wake: Box<dyn Fn() + Send + Sync>,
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
            kept_audio: kept_audio(&recovery.unlisted),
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
            level: AtomicU32::new(NO_LEVEL.to_bits()),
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
    /// Closes every input, performs the queued store work and ends the threads. It does not wait
    /// long for a disk that hangs, also without a Quit before. The store thread then keeps the store
    /// until its call returns or the process ends, and the next launch recovers.
    fn drop(&mut self) {
        let _ = self.shared.work.send(Work::End);
        if let Some(recorder) = self.recorder.take() {
            let _ = recorder.join();
        }
        let wait = if self.shared.state().may_exit {
            LAST_WAIT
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
