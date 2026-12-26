use std::sync::mpsc;
use std::time::Duration;

use rune::{Env, QuitReason, Runtime};
use turnlilt_core::Core;

use super::*;
use crate::testing::{app_with_a_slow_switch, recording_app, recording_core, saved_ui, ui};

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

#[test]
fn the_core_also_quits_when_nothing_asks() {
    let profile = tempfile::tempdir().unwrap();
    let spec = AppSpec::new("Turnlilt", (100.0, 100.0), saved_ui, |_, _| el());
    // As after `Tx::quit`, only `on_quit` is left.
    let app = quits(App::new(spec)).on_quit_request(|_, _| QuitResponse::Quit);
    let mut app = app.headless_runtime((100.0, 100.0), Env::default());
    app.state.core = Some(recording_core(profile.path()));
    let core = app.state.core.as_ref().unwrap().share();
    assert_eq!(app.request_quit(QuitReason::User), QuitResponse::Quit);
    assert!(app.state.core.is_none());
    assert_ended_well(core, profile.path(), "on_quit");
}

#[test]
fn nothing_opens_after_quit() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = recording_app(profile.path());
    app.update(|ui, tx| {
        ui.quit();
        ui.run(Command::Settings, tx);
    });
    assert!(app.state.settings_window.is_none());
}

#[test]
fn keep_recording_gives_up_the_switch() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = app_with_a_slow_switch(profile.path());
    let meeting = |app: &Runtime<Ui>| app.state.state.as_ref().unwrap().meeting.clone();
    let (from, title) = app.state.recording().unwrap();
    let to = sample::destination(Some(&title));
    app.update(|ui, tx| ui.switch_meeting(from, to, tx));
    assert!(meeting(&app).switch.is_some());
    app.update(|ui, tx| ui.run(Command::KeepRecording, tx));
    let kept = meeting(&app);
    assert!(kept.switch.is_none());
    assert_eq!((kept.phase, kept.generation), (Phase::Recording, from));
}

#[test]
fn a_problem_goes_once_its_page_of_system_settings_is_open() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = Runtime::new(
        ui(profile.path()),
        |_, _| el(),
        (100.0, 100.0),
        Env::default(),
    );
    // This core cannot record, so that Start fails.
    let core = Core::open(profile.path()).map(OpenCore::from);
    app.update(|ui, tx| {
        ui.opened(core, tx);
        ui.run(Command::Start, tx);
    });
    let problem = |app: &Runtime<Ui>| {
        let state = app.state.core.as_ref().unwrap().state();
        state.meeting.problem.clone()
    };
    let late = Instant::now() + Duration::from_secs(20);
    while problem(&app).is_none() {
        assert!(Instant::now() < late, "Start did not fail");
        std::thread::sleep(Duration::from_millis(1));
    }
    app.update(|ui, tx| {
        ui.refresh(tx);
        ui.open_settings_page = |_| false;
        ui.run(Command::Fix, tx);
    });
    assert!(problem(&app).is_some() && app.state.refused == Some(Fix::SoftwareUpdate));
    app.update(|ui, tx| {
        ui.open_settings_page = |_| true;
        ui.run(Command::Fix, tx);
    });
    assert!(problem(&app).is_none() && app.state.refused.is_none());
}
