//! Platform-neutral Turnlilt state and persistence.
//!
//! A native host opens one [`Core`] per profile and keeps it for the life of the process.
//! Native clients reach it through `turnlilt-bindings`; this crate never depends on them.

#![forbid(unsafe_code)]

mod error;
mod store;

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::thread::{self, JoinHandle, ThreadId};

pub use error::{CoreError, ErrorCode};
pub use store::DATABASE_FILE;
use store::Store;

const MAX_REQUEST_ID_BYTES: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preferences {
    pub keep_suggestions_floating: bool,
    /// Increases with every committed change. Clients drop states older than the one shown.
    pub revision: u64,
}

/// Receives committed preference changes in revision order on the core's event thread.
pub trait PreferencesObserver: Send + Sync {
    fn preferences_changed(&self, preferences: Preferences);
}

pub struct Core {
    store: Mutex<Store>,
    events: Option<Sender<Preferences>>,
    delivery: Arc<Delivery>,
    event_thread: Option<JoinHandle<()>>,
}

type Observers = Vec<(u64, Arc<dyn PreferencesObserver>)>;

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
        Ok(Self {
            store: Mutex::new(store),
            events: Some(events),
            delivery,
            event_thread: Some(event_thread),
        })
    }

    pub fn preferences(&self) -> Result<Preferences, CoreError> {
        lock(&self.store).preferences()
    }

    /// Persists an explicit value. On failure the stored state is unchanged.
    pub fn set_keep_suggestions_floating(
        &self,
        request_id: &str,
        value: bool,
    ) -> Result<Preferences, CoreError> {
        if request_id.is_empty() || request_id.len() > MAX_REQUEST_ID_BYTES {
            return Err(CoreError::new(ErrorCode::RequestInvalid));
        }
        let mut store = lock(&self.store);
        let (preferences, changed) = store
            .set_keep_suggestions_floating(value)
            .map_err(|error| error.with_request(request_id))?;
        if changed && let Some(events) = &self.events {
            // Queued under the store lock so events keep commit order; delivered without it.
            let _ = events.send(preferences);
        }
        Ok(preferences)
    }

    pub fn subscribe(&self, observer: Arc<dyn PreferencesObserver>) -> Subscription {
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

fn deliver(delivery: &Delivery, events: Receiver<Preferences>) {
    for preferences in events {
        let _in_flight = lock(&delivery.in_flight);
        let observers = lock(&delivery.observers).clone();
        for (id, observer) in observers {
            let subscribed = lock(&delivery.observers)
                .iter()
                .any(|(live, _)| *live == id);
            if subscribed {
                observer.preferences_changed(preferences);
            }
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
