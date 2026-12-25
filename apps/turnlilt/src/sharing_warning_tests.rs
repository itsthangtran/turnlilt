use rune::{App, AppSpec, Env, Key, KeyEvent, Runtime};
use turnlilt_core::{Core, Presentation};

use super::*;
use crate::question::SIZE;
use crate::testing::{LOOKS, assert_nothing_is_cut, element, picture, saved_ui, words};

fn started(share: &str) -> PanelEvent {
    PanelEvent::SharingStarted {
        share: share.into(),
    }
}

fn ended(share: &str) -> PanelEvent {
    PanelEvent::SharingEnded {
        share: share.into(),
    }
}

/// The app during a share, after Show Suggestions was chosen.
fn asked_app() -> (Runtime<Ui>, String, tempfile::TempDir) {
    let profile = tempfile::tempdir().unwrap();
    let spec = AppSpec::new("Turnlilt", (100.0, 100.0), saved_ui, |_, _| rune::el());
    let mut app = App::new(spec).headless_runtime((100.0, 100.0), Env::default());
    app.state.core = Some(std::sync::Arc::new(Core::open(profile.path()).unwrap()));
    app.frame(0.0);
    app.update(|ui, tx| {
        let meeting = PanelEvent::MeetingStarted {
            meeting: "m".into(),
        };
        for event in [meeting, started("a"), PanelEvent::Show] {
            ui.panel_event(event, tx);
        }
    });
    app.frame(0.0);
    let warnings = app.shared_window_keys();
    assert_eq!(warnings.len(), 1);
    let warning = warnings[0].to_owned();
    app.with_window(&warning, |window| window.frame(0.0));
    (app, warning, profile)
}

fn presentation(app: &Runtime<Ui>) -> Presentation {
    let core = app.state.core.as_ref().unwrap();
    core.state().panel.presentation
}

fn finished(app: &mut Runtime<Ui>, shown: bool, how: &str) {
    app.frame(0.0);
    assert!(app.shared_window_keys().is_empty(), "{how} closes it");
    let visible = presentation(app) == Presentation::Visible;
    assert_eq!(visible, shown, "{how}");
    assert!(app.state.warning.is_none(), "{how}");
}

#[test]
fn return_and_escape_cancel_from_every_button() {
    for key in [Key::Enter, Key::Escape] {
        for tabs in 0..2 {
            let (mut app, warning, _profile) = asked_app();
            app.with_window(&warning, |window| {
                assert!(
                    element(window, "cancel").unwrap().focused,
                    "Cancel is the default"
                );
                for _ in 0..tabs {
                    window.key(KeyEvent::from(Key::Tab));
                    window.frame(0.0);
                }
            });
            app.with_window(&warning, |window| {
                window.key(KeyEvent::from(key.clone()));
                window.frame(0.0);
            });
            finished(&mut app, false, "the key");
        }
    }
}

#[test]
fn only_show_shows_the_suggestions() {
    for (button, shown) in [("Show", true), ("Cancel", false)] {
        let (mut app, warning, _profile) = asked_app();
        app.with_window(&warning, |window| window.click_by_role("button", button));
        finished(&mut app, shown, button);
    }
    let (mut app, warning, _profile) = asked_app();
    assert!(app.request_close_window(&warning));
    finished(&mut app, false, "closing");
}

#[test]
fn show_can_be_chosen_with_the_keyboard() {
    let (mut app, warning, _profile) = asked_app();
    app.with_window(&warning, |window| {
        window.key(KeyEvent::from(Key::Tab));
        window.frame(0.0);
        assert!(element(window, "confirm").unwrap().focused);
        window.key(KeyEvent::from(Key::Text(" ".into())));
        window.frame(0.0);
    });
    finished(&mut app, true, "Space");
}

#[test]
fn a_confirmation_counts_for_this_share_only() {
    let (mut app, warning, _profile) = asked_app();
    app.with_window(&warning, |window| window.click_by_role("button", "Show"));
    app.update(|ui, tx| {
        ui.panel_event(ended("a"), tx);
        ui.panel_event(started("b"), tx);
    });
    app.frame(0.0);
    assert_ne!(presentation(&app), Presentation::Visible);
}

#[test]
fn an_answer_to_an_old_question_does_nothing() {
    let (mut app, warning, _profile) = asked_app();
    let old = asked(Some(&warning)).unwrap();
    app.update(|ui, tx| {
        ui.panel_event(ended("a"), tx);
        ui.panel_event(started("b"), tx);
        ui.panel_event(PanelEvent::Show, tx);
        answer(ui, old, true, tx);
    });
    app.frame(0.0);
    let open = app.shared_window_keys();
    assert_eq!(open.len(), 1, "the new question is still there");
    assert_ne!(open[0], warning);
    assert_ne!(presentation(&app), Presentation::Visible);
}

#[test]
fn it_says_who_may_see_them_and_for_how_long() {
    for look in LOOKS {
        let window = crate::testing::window(saved_ui(), view, SIZE, look);
        assert_eq!(
            words(&window),
            [WORDS.question, WORDS.detail, "Show", "Cancel"]
        );
        assert_nothing_is_cut(&window, SIZE.0);
        let default = element(&window, "cancel").unwrap();
        assert_eq!(default.role, "button");
    }
    picture("sharing-warning", view, SIZE, saved_ui);
}
