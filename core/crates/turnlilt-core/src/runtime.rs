//! Runs the session coordinator: takes events from any thread and has each effect performed, in
//! order, on the thread that may wait for it.
//!
//! Lock order: store, coordinator, panel. No thread calls the capture host, an observer or the
//! store while it holds the coordinator.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Instant, SystemTime};

use crate::session::{
    Blocker, Coordinator, Destination, Effect, Event, Gates, Generation, Inputs, MeetingState,
    OperationId, Source,
};
use crate::{CoreError, ErrorCode, Notice, Panel, PanelState, lock};

/// Performs device work for the core. Every method returns at once and reports its result later
/// with [`crate::Core::meeting_event`], from any thread. Called on the core's capture thread.
pub trait CaptureHost: Send + Sync {
    /// Answer with [`Event::InputsChecked`].
    fn check_inputs(&self, operation: OperationId, generation: Generation, inputs: Inputs);
    /// Answer with [`Event::OpenAnswered`], also when it is too late.
    fn open_input(&self, operation: OperationId, generation: Generation, source: Source);
    /// Answer with [`Event::Closed`] once no callback runs any more, also when it is too late.
    fn close_input(&self, operation: OperationId, generation: Generation, source: Source);
    /// Answer with [`Event::DestinationChecked`]. Opens nothing.
    fn check_destination(&self, operation: OperationId, destination: Destination);
}

/// What the clients show, taken at one moment. Each part has its own revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeetingUpdate {
    pub meeting: MeetingState,
    pub panel: PanelState,
}

pub(crate) struct Runtime {
    /// `None` only while it is dropped.
    shared: Option<Arc<Shared>>,
    threads: Vec<JoinHandle<()>>,
}

struct Shared {
    coordinator: Mutex<Coordinator>,
    panel: Arc<Mutex<Panel>>,
    host: OnceLock<Arc<dyn CaptureHost>>,
    notices: Sender<Notice>,
    capture: Sender<Effect>,
    store: Sender<Effect>,
    timers: Sender<Reverse<(Instant, u64)>>,
}

/// No input can open before its setup is saved, and nothing saves one yet.
struct NoGates;

impl Gates for NoGates {
    fn open(&mut self, _: Generation, _: Source) {}
    fn close(&mut self, _: Generation, _: Source) -> u64 {
        0
    }
}

impl Runtime {
    pub(crate) fn new(
        panel: Arc<Mutex<Panel>>,
        notices: Sender<Notice>,
    ) -> Result<Self, CoreError> {
        let (capture, capture_work) = mpsc::channel();
        let (store, store_work) = mpsc::channel();
        let (timers, deadlines) = mpsc::channel();
        let shared = Arc::new(Shared {
            coordinator: Mutex::new(Coordinator::new()),
            panel,
            host: OnceLock::new(),
            notices,
            capture,
            store,
            timers,
        });
        let mut runtime = Self {
            shared: Some(Arc::clone(&shared)),
            threads: Vec::new(),
        };
        let weak = Arc::downgrade(&shared);
        runtime.spawn("turnlilt-capture", {
            let weak = weak.clone();
            move || run_capture(&weak, capture_work)
        })?;
        runtime.spawn("turnlilt-store", {
            let weak = weak.clone();
            move || run_store(&weak, store_work)
        })?;
        runtime.spawn("turnlilt-timers", move || run_timers(&weak, deadlines))?;
        Ok(runtime)
    }

    fn spawn(&mut self, name: &str, work: impl FnOnce() + Send + 'static) -> Result<(), CoreError> {
        let thread = thread::Builder::new()
            .name(name.into())
            .spawn(work)
            .map_err(|_| CoreError::new(ErrorCode::CoreUnavailable))?;
        self.threads.push(thread);
        Ok(())
    }

    fn shared(&self) -> &Shared {
        self.shared.as_ref().expect("only taken by drop")
    }

    /// Returns false if there is one already.
    pub(crate) fn attach(&self, host: Arc<dyn CaptureHost>) -> bool {
        self.shared().host.set(host).is_ok()
    }

    pub(crate) fn update(&self) -> MeetingUpdate {
        let shared = self.shared();
        let coordinator = lock(&shared.coordinator);
        shared.update(coordinator.state())
    }

    pub(crate) fn apply(&self, event: Event) -> MeetingUpdate {
        let starts = matches!(event, Event::Start { .. } | Event::Resume { .. });
        if starts && self.shared().host.get().is_none() {
            return self.update(); // nothing could answer the first check
        }
        self.shared().apply(event)
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        // Ends each thread's channel once no thread uses the shared part any more.
        drop(self.shared.take());
        for thread in self.threads.drain(..) {
            // A client can release the core inside a callback.
            if thread.thread().id() != thread::current().id() {
                let _ = thread.join();
            }
        }
    }
}

impl Shared {
    fn update(&self, meeting: &MeetingState) -> MeetingUpdate {
        MeetingUpdate {
            meeting: meeting.clone(),
            panel: lock(&self.panel).visibility.state(),
        }
    }

    /// Never waits for the disk, a device or a client.
    fn apply(&self, event: Event) -> MeetingUpdate {
        let mut coordinator = lock(&self.coordinator);
        let effects = coordinator.apply(event, SystemTime::now(), &mut NoGates);
        // Queued under the lock, so that their order matches the order of the states. A receiver
        // is gone only while the core is dropped.
        for effect in effects {
            match effect {
                Effect::Panel(event) => {
                    lock(&self.panel).visibility.apply(event);
                }
                Effect::Publish(meeting) => {
                    let _ = self
                        .notices
                        .send(Notice::Meeting(Box::new(self.update(&meeting))));
                }
                Effect::ReadyToQuit => {
                    let _ = self.notices.send(Notice::ReadyToQuit);
                }
                Effect::SetDeadline { operation, after } => {
                    let _ = self
                        .timers
                        .send(Reverse((Instant::now() + after, operation.0)));
                }
                Effect::CheckInputs { .. }
                | Effect::OpenInput { .. }
                | Effect::CloseInput { .. }
                | Effect::CheckDestination { .. } => {
                    let _ = self.capture.send(effect);
                }
                Effect::Prepare { .. }
                | Effect::Discard { .. }
                | Effect::RecordingStarted { .. }
                | Effect::InputLost { .. }
                | Effect::Drain { .. }
                | Effect::EndCommits { .. }
                | Effect::Finalize { .. } => {
                    let _ = self.store.send(effect);
                }
            }
        }
        self.update(coordinator.state())
    }
}

fn run_capture(shared: &Weak<Shared>, work: Receiver<Effect>) {
    for effect in work {
        let Some(host) = shared
            .upgrade()
            .and_then(|shared| shared.host.get().cloned())
        else {
            return;
        };
        match effect {
            Effect::CheckInputs {
                operation,
                generation,
                inputs,
            } => host.check_inputs(operation, generation, inputs),
            Effect::OpenInput {
                operation,
                generation,
                source,
            } => host.open_input(operation, generation, source),
            Effect::CloseInput {
                operation,
                generation,
                source,
            } => host.close_input(operation, generation, source),
            Effect::CheckDestination {
                operation,
                destination,
            } => host.check_destination(operation, destination),
            _ => unreachable!("only capture effects are sent here"),
        }
    }
}

/// The store cannot save a meeting yet, so every setup is refused and no input ever opens.
fn run_store(shared: &Weak<Shared>, work: Receiver<Effect>) {
    for effect in work {
        let Some(shared) = shared.upgrade() else {
            return;
        };
        if let Effect::Prepare { operation, .. } = effect {
            shared.apply(Event::Prepared {
                operation,
                result: Err(Blocker::SetupNotSaved),
            });
        }
    }
}

fn run_timers(shared: &Weak<Shared>, deadlines: Receiver<Reverse<(Instant, u64)>>) {
    let mut pending = BinaryHeap::new();
    loop {
        let received = match pending.peek() {
            None => deadlines.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(&Reverse((at, _))) => {
                deadlines.recv_timeout(Instant::saturating_duration_since(&at, Instant::now()))
            }
        };
        match received {
            Ok(deadline) => pending.push(deadline),
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                let (Some(Reverse((_, operation))), Some(shared)) =
                    (pending.pop(), shared.upgrade())
                else {
                    return;
                };
                shared.apply(Event::Deadline {
                    operation: OperationId(operation),
                });
            }
        }
    }
}
