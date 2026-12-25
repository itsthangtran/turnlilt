use std::sync::mpsc;
use std::time::Duration;

use rune::{QuitReason, Runtime};
use turnlilt_core::Core;

use super::*;
use crate::testing::{recording_app, recording_core};

/// Every input is closed, and the store has everything that was recorded.
fn assert_ended_well(core: Arc<Core>, profile: &std::path::Path, route: &str) {
    let state = core.state();
    assert!(state.may_exit, "{route}: the core was told to quit");
    assert!(!state.meeting.indicator, "{route}: the inputs are closed");
    drop(core);
    let recovered = Core::open(profile).unwrap().state().recovered.clone();
    assert_eq!(recovered, [], "{route}: the meeting was saved");
}

#[test]
fn every_way_out_quits_the_core_first() {
    type End = fn(Runtime<Ui>) -> Option<Runtime<Ui>>;
    fn quit(mut app: Runtime<Ui>, reason: QuitReason) -> Option<Runtime<Ui>> {
        assert_eq!(app.request_quit(reason), QuitResponse::Quit);
        assert!(app.state.core.is_none());
        Some(app)
    }
    let routes: [(&str, End); 3] = [
        // The menu, Command-Q and the Dock.
        ("Quit", |app| quit(app, QuitReason::User)),
        ("Logout", |app| quit(app, QuitReason::SessionEnd)),
        // Rune panics, or cannot start: nothing asks the app, and its state is dropped.
        ("Dropped", |app| {
            drop(app);
            None
        }),
    ];
    for (route, end) in routes {
        let profile = tempfile::tempdir().unwrap();
        let app = recording_app(profile.path());
        let core = app.state.core.as_ref().unwrap().share();
        let app = end(app);
        assert_ended_well(core, profile.path(), route);
        drop(app);
    }
}

#[test]
fn a_profile_that_opens_after_quit_is_closed_again() {
    let (other, profile) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = recording_app(other.path());
    let core = recording_core(profile.path());
    let shared = core.share();
    app.update(|ui, tx| {
        ui.quit();
        ui.opened(Ok(core), tx);
        assert!(ui.core.is_none());
    });
    assert_ended_well(shared, profile.path(), "Quit during the launch");
}

#[test]
fn a_save_that_hangs_keeps_neither_the_inputs_open_nor_the_app_running() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = recording_app(profile.path());
    let core = app.state.core.as_ref().unwrap().share();
    let saver = Saver::new(Arc::clone(&core)).unwrap();
    let (go_on, wait) = mpsc::channel::<()>();
    let (starts, started) = mpsc::channel();
    let hang = move |_: &Core, _: &str| {
        starts.send(()).unwrap();
        wait.recv()
    };
    saver.save(hang, |_| {});
    started.recv().unwrap();
    app.state.saver = Some(saver);
    let (closes, closed) = mpsc::channel();
    let (watched, asked) = (Arc::downgrade(&core), Instant::now());
    let _subscription = core.on_change(move || {
        let core = watched.upgrade();
        if core.is_some_and(|core| !core.state().meeting.indicator) {
            let _ = closes.send(asked.elapsed());
        }
    });
    assert_eq!(app.request_quit(QuitReason::User), QuitResponse::Quit);
    let closed = closed.recv().unwrap();
    // The app waits five seconds for the save.
    assert!(closed < Duration::from_secs(4), "{closed:?}");
    let state = core.state();
    assert!(state.may_exit && !state.meeting.indicator);
    drop(go_on);
}
