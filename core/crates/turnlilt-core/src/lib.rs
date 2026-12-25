//! Platform-neutral Turnlilt state and persistence.
//!
//! A native host opens one [`Core`] per profile and keeps it for the life of the process.
//! Native clients reach it through `turnlilt-bindings`; this crate never depends on them.

pub mod audio;
mod error;
mod media;
mod placement;
mod runtime;
pub mod session;
mod shortcut;
mod store;
mod visibility;

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::thread::{self, JoinHandle, ThreadId};

pub use error::{CoreError, ErrorCode};
use placement::Placement;
pub use placement::{Display, PanelPlacement, Rect, RelativeBounds};
use runtime::Runtime;
pub use runtime::{CaptureHost, MeetingUpdate};
pub use shortcut::Shortcut;
use store::Store;
pub use store::{DATABASE_FILE, KeepAudio, V1_BACKUP_FILE};
use visibility::Visibility;
pub use visibility::{PanelEvent, PanelState, Presentation};

const MAX_REQUEST_ID_BYTES: usize = 128;

#[derive(Debug, Clone, PartialEq)]
pub struct Preferences {
    pub placement: PanelPlacement,
    /// `None` when the user turned the shortcut off.
    pub hide_shortcut: Option<Shortcut>,
    /// Applies to new recordings only.
    pub keep_audio: KeepAudio,
    /// Increases with every committed change. Clients drop states older than the one shown.
    pub revision: u64,
}

/// Receives committed preference changes in revision order on the core's event thread.
pub trait PreferencesObserver: Send + Sync {
    fn preferences_changed(&self, preferences: Preferences);
}

/// Receives every change of the meeting in revision order on the core's event thread.
pub trait MeetingObserver: Send + Sync {
    fn meeting_changed(&self, update: MeetingUpdate);
    /// The app may exit now. Follows [`session::Event::Quit`] once.
    fn ready_to_quit(&self);
}

pub struct Core {
    store: Mutex<Store>,
    /// Separate from the store and never held during a write, so that Hide does not wait for the
    /// disk. Lock the store first when both are needed.
    panel: Arc<Mutex<Panel>>,
    /// `None` only while the core is dropped, like `events`.
    runtime: Option<Runtime>,
    events: Option<Sender<Notice>>,
    delivery: Arc<Delivery>,
    event_thread: Option<JoinHandle<()>>,
}

struct Panel {
    visibility: Visibility,
    placement: Placement,
}

/// What the event thread delivers.
enum Notice {
    Preferences(Preferences),
    Meeting(Box<MeetingUpdate>),
    ReadyToQuit,
}

#[derive(Clone)]
enum Observer {
    Preferences(Arc<dyn PreferencesObserver>),
    Meeting(Arc<dyn MeetingObserver>),
}

type Observers = Vec<(u64, Observer)>;

#[derive(Default)]
struct Delivery {
    observers: Mutex<Observers>,
    next_id: AtomicU64,
    /// Held while one event is delivered, so `cancel` can wait for an in-flight callback.
    in_flight: Mutex<()>,
    thread: OnceLock<ThreadId>,
}

impl Core {
    /// Opens the profile's store. Fails if another core holds it; never creates a fallback.
    pub fn open(profile_dir: &Path) -> Result<Self, CoreError> {
        let store = Store::open(profile_dir)?;
        let placement = Placement::new(store.preferences()?.placement);
        let delivery = Arc::new(Delivery::default());
        let (events, receiver) = mpsc::channel();
        let event_thread = thread::Builder::new()
            .name("turnlilt-events".into())
            .spawn({
                let delivery = Arc::clone(&delivery);
                move || deliver(&delivery, receiver)
            })
            .map_err(|_| CoreError::new(ErrorCode::CoreUnavailable))?;
        let _ = delivery.thread.set(event_thread.thread().id());
        let panel = Arc::new(Mutex::new(Panel {
            visibility: Visibility::default(),
            placement,
        }));
        let runtime = Runtime::new(Arc::clone(&panel), events.clone())?;
        Ok(Self {
            store: Mutex::new(store),
            panel,
            runtime: Some(runtime),
            events: Some(events),
            delivery,
            event_thread: Some(event_thread),
        })
    }

    pub fn preferences(&self) -> Result<Preferences, CoreError> {
        lock(&self.store).preferences()
    }

    /// Persists an explicit shortcut, or turns it off. On failure the stored state is unchanged.
    pub fn set_hide_shortcut(
        &self,
        request_id: &str,
        shortcut: Option<Shortcut>,
    ) -> Result<Preferences, CoreError> {
        self.write(request_id, |store| {
            if shortcut.is_some_and(|shortcut| !shortcut.is_valid()) {
                return Err(CoreError::new(ErrorCode::RequestInvalid));
            }
            store.set_hide_shortcut(shortcut)
        })
    }

    /// Persists the position from the last [`Core::panel_moved`]. After a failure the panel keeps
    /// its position for this run, the stored state is unchanged and the call can be repeated.
    pub fn save_panel_placement(&self, request_id: &str) -> Result<Preferences, CoreError> {
        self.write(request_id, |store| {
            let placement = lock(&self.panel).placement.saved.clone();
            store.save_placement(&placement)
        })
    }

    fn write(
        &self,
        request_id: &str,
        change: impl FnOnce(&mut Store) -> Result<(Preferences, bool), CoreError>,
    ) -> Result<Preferences, CoreError> {
        if request_id.is_empty() || request_id.len() > MAX_REQUEST_ID_BYTES {
            return Err(CoreError::new(ErrorCode::RequestInvalid));
        }
        let mut store = lock(&self.store);
        let (preferences, changed) =
            change(&mut store).map_err(|error| error.with_request(request_id))?;
        if changed && let Some(events) = &self.events {
            // Queued under the store lock so events keep commit order; delivered without it.
            let _ = events.send(Notice::Preferences(preferences.clone()));
        }
        Ok(preferences)
    }

    /// Applies one observation or user action and returns what may be on screen. Never waits for
    /// the disk.
    pub fn panel_event(&self, event: PanelEvent) -> PanelState {
        lock(&self.panel).visibility.apply(event)
    }

    /// Where a panel of this size belongs, visible or not. `None` when no display is usable.
    pub fn panel_frame(&self, displays: &[Display], width: f64, height: f64) -> Option<Rect> {
        lock(&self.panel).placement.frame(displays, width, height)
    }

    /// Records that the user moved the panel. Report explicit moves only, never a move by the
    /// system or the app. Returns false when no display can take it.
    pub fn panel_moved(&self, displays: &[Display], frame: Rect) -> bool {
        lock(&self.panel).placement.moved(displays, frame)
    }

    /// Connects the app to its devices. Without it a meeting cannot start. Returns false if it was
    /// connected already.
    pub fn attach_capture(&self, host: Arc<dyn CaptureHost>) -> bool {
        self.runtime().attach(host)
    }

    pub fn meeting(&self) -> MeetingUpdate {
        self.runtime().update()
    }

    /// Applies one user action, device result or observation and returns what to show now. Never
    /// waits for the disk or a device.
    pub fn meeting_event(&self, event: session::Event) -> MeetingUpdate {
        self.runtime().apply(event)
    }

    fn runtime(&self) -> &Runtime {
        self.runtime.as_ref().expect("only taken by drop")
    }

    pub fn subscribe(&self, observer: Arc<dyn PreferencesObserver>) -> Subscription {
        self.observe(Observer::Preferences(observer))
    }

    pub fn subscribe_meeting(&self, observer: Arc<dyn MeetingObserver>) -> Subscription {
        self.observe(Observer::Meeting(observer))
    }

    fn observe(&self, observer: Observer) -> Subscription {
        let id = self.delivery.next_id.fetch_add(1, Ordering::Relaxed);
        lock(&self.delivery.observers).push((id, observer));
        Subscription {
            delivery: Arc::downgrade(&self.delivery),
            id,
        }
    }
}

impl Drop for Core {
    /// Delivers queued events, then stops the event thread before the store closes.
    fn drop(&mut self) {
        drop(self.runtime.take());
        drop(self.events.take());
        if let Some(event_thread) = self.event_thread.take()
            && event_thread.thread().id() != thread::current().id()
        {
            let _ = event_thread.join();
        }
    }
}

/// Detaches its observer on [`Subscription::cancel`] or drop.
pub struct Subscription {
    delivery: Weak<Delivery>,
    id: u64,
}

impl Subscription {
    /// After this returns no further callback reaches the observer. Outside a callback it
    /// waits for an in-flight delivery; inside one it only prevents later deliveries.
    pub fn cancel(&self) {
        let Some(delivery) = self.delivery.upgrade() else {
            return;
        };
        // Foreign destructors may detach another subscription. Release outside the registry lock.
        let removed = {
            let mut observers = lock(&delivery.observers);
            observers
                .iter()
                .position(|(id, _)| *id == self.id)
                .map(|index| observers.remove(index))
        };
        drop(removed);
        if delivery.thread.get() != Some(&thread::current().id()) {
            drop(lock(&delivery.in_flight));
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn deliver(delivery: &Delivery, events: Receiver<Notice>) {
    for notice in events {
        let _in_flight = lock(&delivery.in_flight);
        let observers = lock(&delivery.observers).clone();
        for (id, observer) in observers {
            let subscribed = lock(&delivery.observers)
                .iter()
                .any(|(live, _)| *live == id);
            if subscribed {
                match (observer, &notice) {
                    (Observer::Preferences(observer), Notice::Preferences(preferences)) => {
                        observer.preferences_changed(preferences.clone());
                    }
                    (Observer::Meeting(observer), Notice::Meeting(update)) => {
                        observer.meeting_changed((**update).clone());
                    }
                    (Observer::Meeting(observer), Notice::ReadyToQuit) => observer.ready_to_quit(),
                    _ => {}
                }
            }
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
