use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use tempfile::TempDir;
use turnlilt_core::{
    CaptionStyle, Core, DATABASE_FILE, Display, ErrorCode, KeepAudio, Opacity, PanelEvent,
    Preferences, PreferencesObserver, Presentation, Rect, Shortcut, Subscription, TextSize,
};

const WAIT: Duration = Duration::from_secs(5);

const OTHER: Shortcut = Shortcut {
    key: 'J',
    ..Shortcut::DEFAULT
};

/// A store without a saved position, and with Keep Audio off.
fn state(hide_shortcut: Option<Shortcut>, revision: u64) -> Preferences {
    Preferences {
        placement: Default::default(),
        hide_shortcut,
        keep_audio: KeepAudio::Off,
        captions: CaptionStyle::default(),
        revision,
    }
}

fn display(id: &str, x: f64) -> Display {
    Display {
        id: id.into(),
        visible: Rect {
            x,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        },
        mirrors: None,
        has_camera: false,
        is_current: false,
    }
}

fn at(x: f64, y: f64) -> Rect {
    Rect {
        x,
        y,
        width: 440.0,
        height: 200.0,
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
fn empty_store_has_defaults_and_persists_explicit_values() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    assert_eq!(
        core.preferences().unwrap(),
        state(Some(Shortcut::DEFAULT), 0)
    );
    assert_eq!(
        core.set_hide_shortcut("r1", Some(OTHER)).unwrap(),
        state(Some(OTHER), 1)
    );
    drop(core);

    let core = Core::open(profile.path()).unwrap();
    assert_eq!(core.preferences().unwrap(), state(Some(OTHER), 1));
    assert_eq!(
        core.set_hide_shortcut("r2", Some(OTHER)).unwrap(),
        state(Some(OTHER), 1),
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
    let error = core.set_hide_shortcut("r1", Some(OTHER)).unwrap_err();
    assert_eq!(error.code(), ErrorCode::StoreWriteFailed);
    assert_eq!(error.code().as_str(), "store.write_failed");
    assert_eq!(error.request_id(), Some("r1"));
    assert_eq!(
        core.preferences().unwrap(),
        state(Some(Shortcut::DEFAULT), 0)
    );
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
            .set_hide_shortcut(&request_id, Some(OTHER))
            .unwrap_err();
        assert_eq!(error.code(), ErrorCode::RequestInvalid);
    }
    assert_eq!(
        core.preferences().unwrap(),
        state(Some(Shortcut::DEFAULT), 0)
    );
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

    core.set_hide_shortcut("r1", Some(OTHER)).unwrap();
    assert_eq!(
        first_events.recv_timeout(WAIT).unwrap(),
        state(Some(OTHER), 1)
    );
    assert_eq!(
        second_events.recv_timeout(WAIT).unwrap(),
        state(Some(OTHER), 1)
    );

    drop(first_subscription);
    core.set_hide_shortcut("r2", None).unwrap();
    assert_eq!(second_events.recv_timeout(WAIT).unwrap(), state(None, 2));
    drop(core);
    assert!(first_events.try_recv().is_err());
}

#[test]
fn close_drains_pending_events_in_revision_order() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    let (observer, events) = recorder();
    let _subscription = core.subscribe(observer);
    for (index, value) in [Some(OTHER), None, Some(OTHER)].into_iter().enumerate() {
        core.set_hide_shortcut(&format!("r{index}"), value).unwrap();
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

    core.set_hide_shortcut("r1", Some(OTHER)).unwrap();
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

    core.set_hide_shortcut("r2", None).unwrap();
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
    core.set_hide_shortcut("r1", Some(OTHER)).unwrap();
    core.set_hide_shortcut("r2", None).unwrap();
    drop(core);
    assert_eq!(*observer.calls.lock().unwrap(), 1);
}

#[test]
fn unusable_shortcuts_are_rejected() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    let plain = Shortcut {
        control: false,
        command: false,
        ..OTHER
    };
    let lowercase = Shortcut { key: 'h', ..OTHER };
    let separator = Shortcut { key: '+', ..OTHER };
    for shortcut in [plain, lowercase, separator] {
        let error = core.set_hide_shortcut("r1", Some(shortcut)).unwrap_err();
        assert_eq!(error.code(), ErrorCode::RequestInvalid);
        assert_eq!(error.request_id(), Some("r1"));
    }
    assert_eq!(core.preferences().unwrap().revision, 0);
}

#[test]
fn every_modifier_survives_a_reopen() {
    let profile = TempDir::new().unwrap();
    let all = Shortcut {
        key: '7',
        control: true,
        alt: true,
        shift: true,
        command: true,
    };
    let one = Shortcut {
        alt: false,
        shift: false,
        command: false,
        ..all
    };
    for shortcut in [Some(all), Some(one), None] {
        let core = Core::open(profile.path()).unwrap();
        core.set_hide_shortcut("r", shortcut).unwrap();
        drop(core);
        let core = Core::open(profile.path()).unwrap();
        assert_eq!(core.preferences().unwrap().hide_shortcut, shortcut);
    }
}

#[test]
fn the_look_of_the_captions_survives_a_reopen() {
    let profile = TempDir::new().unwrap();
    let default = CaptionStyle {
        size: TextSize::M,
        opacity: Opacity::Full,
        vietnamese: true,
    };
    assert_eq!(CaptionStyle::default(), default);
    let sizes = [TextSize::S, TextSize::L, TextSize::XL, TextSize::M];
    let opacities = [Opacity::Percent90, Opacity::Percent80, Opacity::Full];
    for (index, size) in sizes.into_iter().enumerate() {
        let captions = CaptionStyle {
            size,
            opacity: opacities[index % 3],
            vietnamese: index % 2 == 1,
        };
        let core = Core::open(profile.path()).unwrap();
        core.set_captions("r", captions).unwrap();
        drop(core);
        let core = Core::open(profile.path()).unwrap();
        assert_eq!(core.preferences().unwrap().captions, captions);
    }
}

#[test]
fn a_drag_is_saved_per_display_and_restored() {
    let profile = TempDir::new().unwrap();
    let both = [display("left", 0.0), display("right", 1920.0)];
    let core = Core::open(profile.path()).unwrap();
    core.panel_frame(&both, 440.0, 200.0).unwrap();
    let automatic = core.save_panel_placement("r0").unwrap();
    assert_eq!(automatic, state(Some(Shortcut::DEFAULT), 0));
    for (frame, revision) in [(at(100.0, 200.0), 1), (at(2500.0, 600.0), 2)] {
        assert!(core.panel_moved(&both, frame));
        for _ in 0..2 {
            assert_eq!(core.save_panel_placement("r").unwrap().revision, revision);
        }
    }
    drop(core);

    let core = Core::open(profile.path()).unwrap();
    let restored = core.panel_frame(&both, 440.0, 200.0);
    assert_eq!(restored, Some(at(2500.0, 600.0)));
    let fallback = core.panel_frame(&both[..1], 440.0, 200.0);
    assert_eq!(fallback, Some(at(100.0, 200.0)));
    assert_eq!(core.save_panel_placement("r").unwrap().revision, 2);
}

#[test]
fn failed_position_save_stores_nothing_and_can_be_repeated() {
    let profile = TempDir::new().unwrap();
    drop(Core::open(profile.path()).unwrap());
    // Fails after the bounds are written, so this also proves that both tables change together.
    database(&profile)
        .execute_batch(
            "CREATE TRIGGER fail_writes BEFORE UPDATE ON preferences
             WHEN EXISTS (SELECT 1 FROM panel_bounds WHERE top > 0.3)
             BEGIN SELECT RAISE(ABORT, 'injected'); END;",
        )
        .unwrap();
    let displays = [display("only", 0.0)];
    let core = Core::open(profile.path()).unwrap();
    let low = at(300.0, 400.0);
    assert!(core.panel_moved(&displays, low));
    let error = core.save_panel_placement("r1").unwrap_err();
    assert_eq!(error.code(), ErrorCode::StoreWriteFailed);
    assert_eq!(error.request_id(), Some("r1"));
    let stored = core.preferences().unwrap();
    assert_eq!(stored, state(Some(Shortcut::DEFAULT), 0));
    let kept = core.panel_frame(&displays, 440.0, 200.0);
    assert_eq!(kept, Some(low), "the panel stays where it was dropped");
    assert!(core.panel_moved(&displays, at(300.0, 100.0)));
    assert_eq!(core.save_panel_placement("r2").unwrap().revision, 1);
}

#[test]
fn a_sharing_exception_is_never_stored() {
    let profile = TempDir::new().unwrap();
    let meeting = || "a".to_owned();
    let share = || PanelEvent::SharingStarted { share: "s".into() };
    let core = Core::open(profile.path()).unwrap();
    core.panel_event(PanelEvent::MeetingStarted { meeting: meeting() });
    core.panel_event(share());
    let warning = core.panel_event(PanelEvent::Show).warning.unwrap();
    let confirmed = core.panel_event(PanelEvent::ConfirmShow { warning });
    assert_eq!(confirmed.presentation, Presentation::Visible);
    assert_eq!(core.preferences().unwrap().revision, 0);
    drop(core);

    let core = Core::open(profile.path()).unwrap();
    core.panel_event(PanelEvent::MeetingStarted { meeting: meeting() });
    let state = core.panel_event(share());
    assert_eq!(state.presentation, Presentation::HiddenForSharing);
}

#[test]
fn unplugging_while_hidden_reveals_nothing() {
    let profile = TempDir::new().unwrap();
    let both = [display("left", 0.0), display("right", 1920.0)];
    let core = Core::open(profile.path()).unwrap();
    core.panel_event(PanelEvent::MeetingStarted {
        meeting: "a".into(),
    });
    assert!(core.panel_moved(&both, at(2500.0, 600.0)));
    let hidden = core.panel_event(PanelEvent::Hide);
    let fallback = core.panel_frame(&both[..1], 440.0, 200.0).unwrap();
    assert!(fallback.x + fallback.width <= 1920.0);
    // A repeated Hide changes nothing, so it reads the state.
    assert_eq!(core.panel_event(PanelEvent::Hide), hidden);
    let returned = core.panel_frame(&both, 440.0, 200.0);
    assert_eq!(returned, Some(at(2500.0, 600.0)));
    let shown = core.panel_event(PanelEvent::Show);
    assert_eq!(shown.presentation, Presentation::Visible);
}
