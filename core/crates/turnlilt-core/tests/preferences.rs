use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use tempfile::TempDir;
use turnlilt_core::{
    Core, DATABASE_FILE, ErrorCode, Preferences, PreferencesObserver, Subscription,
};

const WAIT: Duration = Duration::from_secs(5);

fn state(keep_suggestions_floating: bool, revision: u64) -> Preferences {
    Preferences {
        keep_suggestions_floating,
        revision,
    }
}

fn database(profile: &TempDir) -> rusqlite::Connection {
    rusqlite::Connection::open(profile.path().join(DATABASE_FILE)).unwrap()
}

struct Recorder(Mutex<Sender<Preferences>>);

fn recorder() -> (Arc<Recorder>, Receiver<Preferences>) {
    let (sender, receiver) = mpsc::channel();
    (Arc::new(Recorder(Mutex::new(sender))), receiver)
}

impl PreferencesObserver for Recorder {
    fn preferences_changed(&self, preferences: Preferences) {
        let _ = self.0.lock().unwrap().send(preferences);
    }
}

#[test]
fn empty_store_defaults_off_and_persists_explicit_values() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    assert_eq!(core.preferences().unwrap(), state(false, 0));
    assert_eq!(
        core.set_keep_suggestions_floating("r1", true).unwrap(),
        state(true, 1)
    );
    drop(core);

    let core = Core::open(profile.path()).unwrap();
    assert_eq!(core.preferences().unwrap(), state(true, 1));
    assert_eq!(
        core.set_keep_suggestions_floating("r2", true).unwrap(),
        state(true, 1),
        "repeating the stored value changes nothing"
    );
}

#[test]
fn failed_write_reports_code_and_keeps_state() {
    let profile = TempDir::new().unwrap();
    drop(Core::open(profile.path()).unwrap());
    database(&profile)
        .execute_batch(
            "CREATE TRIGGER fail_writes BEFORE UPDATE ON preferences
             BEGIN SELECT RAISE(ABORT, 'injected'); END;",
        )
        .unwrap();

    let core = Core::open(profile.path()).unwrap();
    let (observer, events) = recorder();
    let _subscription = core.subscribe(observer);
    let error = core.set_keep_suggestions_floating("r1", true).unwrap_err();
    assert_eq!(error.code(), ErrorCode::StoreWriteFailed);
    assert_eq!(error.code().as_str(), "store.write_failed");
    assert_eq!(error.request_id(), Some("r1"));
    assert_eq!(core.preferences().unwrap(), state(false, 0));
    drop(core);
    assert!(
        events.try_recv().is_err(),
        "a failed write publishes nothing"
    );
}

#[test]
fn invalid_request_is_rejected_without_writing() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    for request_id in [String::new(), "x".repeat(129)] {
        let error = core
            .set_keep_suggestions_floating(&request_id, true)
            .unwrap_err();
        assert_eq!(error.code(), ErrorCode::RequestInvalid);
    }
    assert_eq!(core.preferences().unwrap(), state(false, 0));
}

#[test]
fn one_core_owns_a_profile() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    let error = Core::open(profile.path()).err().unwrap();
    assert_eq!(error.code(), ErrorCode::StoreInUse);
    drop(core);
    assert!(Core::open(profile.path()).is_ok());
}

#[test]
fn newer_schema_is_refused_without_fallback() {
    let profile = TempDir::new().unwrap();
    drop(Core::open(profile.path()).unwrap());
    database(&profile)
        .execute_batch("PRAGMA user_version = 99;")
        .unwrap();
    let error = Core::open(profile.path()).err().unwrap();
    assert_eq!(error.code(), ErrorCode::StoreIncompatible);
}

#[test]
fn unusable_profile_location_fails_to_open() {
    let parent = TempDir::new().unwrap();
    let file = parent.path().join("not-a-directory");
    std::fs::write(&file, b"").unwrap();
    let error = Core::open(&file).err().unwrap();
    assert_eq!(error.code(), ErrorCode::StoreUnavailable);
}

#[test]
fn closing_one_observer_keeps_the_other() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    let (first, first_events) = recorder();
    let (second, second_events) = recorder();
    let first_subscription = core.subscribe(first);
    let _second_subscription = core.subscribe(second);

    core.set_keep_suggestions_floating("r1", true).unwrap();
    assert_eq!(first_events.recv_timeout(WAIT).unwrap(), state(true, 1));
    assert_eq!(second_events.recv_timeout(WAIT).unwrap(), state(true, 1));

    drop(first_subscription);
    core.set_keep_suggestions_floating("r2", false).unwrap();
    assert_eq!(second_events.recv_timeout(WAIT).unwrap(), state(false, 2));
    drop(core);
    assert!(first_events.try_recv().is_err());
}

#[test]
fn close_drains_pending_events_in_revision_order() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    let (observer, events) = recorder();
    let _subscription = core.subscribe(observer);
    for (index, value) in [true, false, true].into_iter().enumerate() {
        core.set_keep_suggestions_floating(&format!("r{index}"), value)
            .unwrap();
    }
    drop(core);
    let revisions: Vec<u64> = events.try_iter().map(|event| event.revision).collect();
    assert_eq!(revisions, [1, 2, 3]);
}

struct Blocking {
    entered: Mutex<Sender<()>>,
    release: Mutex<Receiver<()>>,
    calls: Mutex<u32>,
}

impl PreferencesObserver for Blocking {
    fn preferences_changed(&self, _: Preferences) {
        *self.calls.lock().unwrap() += 1;
        let _ = self.entered.lock().unwrap().send(());
        let _ = self.release.lock().unwrap().recv_timeout(WAIT);
    }
}

#[test]
fn cancel_waits_for_an_in_flight_callback_and_stops_later_ones() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    let (entered_tx, entered) = mpsc::channel();
    let (release, release_rx) = mpsc::channel();
    let observer = Arc::new(Blocking {
        entered: Mutex::new(entered_tx),
        release: Mutex::new(release_rx),
        calls: Mutex::new(0),
    });
    let subscription = core.subscribe(observer.clone());

    core.set_keep_suggestions_floating("r1", true).unwrap();
    entered.recv_timeout(WAIT).unwrap();
    let (returned_tx, returned) = mpsc::channel();
    let canceller = std::thread::spawn(move || {
        subscription.cancel();
        returned_tx.send(()).unwrap();
    });
    assert_eq!(
        returned.recv_timeout(Duration::from_millis(200)),
        Err(RecvTimeoutError::Timeout),
        "cancel must not return while the callback runs"
    );
    release.send(()).unwrap();
    returned.recv_timeout(WAIT).unwrap();
    canceller.join().unwrap();

    core.set_keep_suggestions_floating("r2", false).unwrap();
    drop(core);
    assert_eq!(*observer.calls.lock().unwrap(), 1);
}

struct SelfCancelling {
    subscription: OnceLock<Subscription>,
    calls: Mutex<u32>,
}

impl PreferencesObserver for SelfCancelling {
    fn preferences_changed(&self, _: Preferences) {
        *self.calls.lock().unwrap() += 1;
        if let Some(subscription) = self.subscription.get() {
            subscription.cancel();
        }
    }
}

#[test]
fn callback_may_cancel_its_own_subscription_without_deadlock() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    let observer = Arc::new(SelfCancelling {
        subscription: OnceLock::new(),
        calls: Mutex::new(0),
    });
    let _ = observer.subscription.set(core.subscribe(observer.clone()));
    core.set_keep_suggestions_floating("r1", true).unwrap();
    core.set_keep_suggestions_floating("r2", false).unwrap();
    drop(core);
    assert_eq!(*observer.calls.lock().unwrap(), 1);
}
