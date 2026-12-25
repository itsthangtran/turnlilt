use rune::{Key, KeyEvent, Runtime};
use turnlilt_core::session::Phase;
use turnlilt_core::{PanelEvent, Presentation};

use super::*;
use crate::testing::{focused, recording_app};
use crate::{sample, switch_question};

#[test]
fn space_and_return_in_a_new_window_change_nothing() {
    type Open = fn(&mut Ui, &mut Tx);
    // What opens the window, and what then has the keyboard.
    let windows: [(Open, &str); 3] = [
        (|ui, tx| open(ui, tx, WindowId::Settings), "modifiers"),
        (|ui, tx| ui.panel_event(PanelEvent::Show, tx), "cancel"),
        (
            |ui, tx| switch_question::ask(ui, sample::destination(None), tx),
            "cancel",
        ),
    ];
    let profile = tempfile::tempdir().unwrap();
    let mut app = recording_app(profile.path());
    // During a share, with the suggestions hidden.
    app.update(|ui, tx| {
        let share = PanelEvent::SharingStarted {
            share: "screen".into(),
        };
        ui.panel_event(share, tx);
    });
    let seen = |app: &Runtime<Ui>| {
        let state = app.state.core.as_ref().unwrap().state();
        let meeting = (state.meeting.phase, state.meeting.generation);
        (meeting, state.preferences.clone(), state.panel.presentation)
    };
    let before = seen(&app);
    assert_eq!(before.0.0, Phase::Recording);
    assert_ne!(before.2, Presentation::Visible);
    for navigation in [true, false] {
        for key in [Key::Text(" ".into()), Key::Enter] {
            for (open, first) in windows {
                app.update(|ui, tx| {
                    ui.keyboard_navigation = if navigation { || true } else { || false };
                    open(ui, tx);
                });
                app.frame(0.0);
                let shown = app.shared_window_keys();
                assert_eq!(shown.len(), 1);
                let shown = shown[0].to_owned();
                app.with_window(&shown, |window| {
                    window.frame(0.0);
                    window.frame(0.0);
                    // A question always takes the keyboard, on its safe answer.
                    let expected = (navigation || first == "cancel").then_some(first);
                    assert_eq!(focused(window).as_deref(), expected, "{shown}");
                    window.key(KeyEvent::from(key.clone()));
                    window.frame(0.0);
                });
                app.frame(0.0);
                assert_eq!(seen(&app), before, "{key:?} in {shown}");
                app.request_close_window(&shown);
                app.frame(0.0);
                assert!(app.shared_window_keys().is_empty(), "{shown} is closed");
            }
        }
    }
}

#[test]
fn choosing_settings_again_brings_the_open_window_to_the_front() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = recording_app(profile.path());
    let choose = |app: &mut Runtime<Ui>| {
        app.update(|ui, tx| open(ui, tx, WindowId::Settings));
        app.frame(0.0);
        assert_eq!(app.shared_window_keys(), ["settings"]);
    };
    choose(&mut app);
    // The user is in the call, and Settings is behind it.
    app.with_window("settings", |window| window.window_focus(false));
    assert_eq!(app.focused_window_key(), None);
    choose(&mut app);
    assert_eq!(app.focused_window_key(), Some("settings"));
    app.request_close_window("settings");
    app.frame(0.0);
    assert!(app.shared_window_keys().is_empty());
    choose(&mut app);
}

#[test]
fn a_closed_question_keeps_the_meeting() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = recording_app(profile.path());
    let recorded = |app: &Runtime<Ui>| {
        let state = app.state.core.as_ref().unwrap().state();
        (
            state.meeting.phase,
            state.meeting.generation,
            state.meeting.switch.clone(),
        )
    };
    let before = recorded(&app);
    app.update(|ui, tx| switch_question::ask(ui, sample::destination(None), tx));
    app.frame(0.0);
    let question = app.shared_window_keys()[0].to_owned();
    app.request_close_window(&question);
    app.frame(0.0);
    assert!(app.shared_window_keys().is_empty() && app.state.leaving.is_none());
    assert_eq!(recorded(&app), before);
    assert_eq!(before.0, Phase::Recording);
}
