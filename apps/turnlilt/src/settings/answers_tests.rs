use rune::Cx;

use super::*;
use crate::settings::SIZE;
use crate::settings::tests::Live;
use crate::testing::{
    LIGHT, LOOKS, assert_nothing_is_cut, element, focused, picture, saved_ui, settle, state,
    window, words,
};

const FIELD: &str = "instruction";

fn reveal(live: &mut Live, key: &str) {
    live.window.update(|_, tx| tx.scroll_into_view(key));
    live.draw();
}

fn stored(live: &Live) -> AnswerSettings {
    live.core.preferences().unwrap().answers
}

fn type_instruction(live: &mut Live, typed: &str) {
    reveal(live, FIELD);
    live.window.click(FIELD);
    live.draw();
    live.window.key(KeyEvent::from(Key::Text(typed.into())));
    live.draw();
}

fn wait_until_stored(live: &mut Live, text: &str) {
    let core = std::sync::Arc::clone(&live.core);
    live.wait(|_| core.preferences().unwrap().answers.instruction.as_str() == text);
}

fn press_switch(live: &mut Live) {
    reveal(live, "answers-on");
    live.window.click_by_role("switch", SWITCH);
    live.draw();
}

fn is_switch_on(live: &Live) -> bool {
    let tree = live.window.accessibility_tree();
    let mut nodes = tree.nodes.iter().map(|(_, node)| node);
    let node = nodes.find(|node| node.label() == Some(SWITCH)).unwrap();
    node.toggled() == Some(rune::rune_a11y::Toggled::True)
}

#[test]
fn answers_are_off_until_the_user_turns_them_on_and_off_again() {
    let mut live = Live::open();
    assert!(!is_switch_on(&live) && !stored(&live).is_on);
    assert!(live.says(WHAT_IS_SENT) && live.says(OTHERS_TOO));
    live.window.state.settings.answers.has_claude_code = false;
    for expected in [true, false] {
        press_switch(&mut live);
        live.wait(|ui| ui.settings.answers.switch.waiting == 0);
        assert_eq!(
            (is_switch_on(&live), stored(&live).is_on),
            (expected, expected)
        );
        assert!(live.says("Not installed"));
    }
}

#[test]
fn a_switch_that_could_not_be_saved_goes_back() {
    let mut live = Live::open();
    let (go_on, wait) = std::sync::mpsc::channel::<()>();
    let saver = live.window.state.saver.as_ref().unwrap();
    saver.save(move |_| wait.recv(), |_| {});
    press_switch(&mut live);
    let switch = live.window.find_by_role("switch", SWITCH).unwrap();
    assert!(switch.disabled && !is_switch_on(&live), "it waits");
    live.window
        .update(|ui, tx| ui.saved(Request::AnswersOn, true, tx));
    live.draw();
    assert!(!is_switch_on(&live) && live.says(messages::SETTING_NOT_SAVED));
    drop(go_on);
}

#[test]
fn off_shows_at_once_and_says_when_it_could_not_be_saved() {
    let mut live = Live::open();
    press_switch(&mut live);
    live.wait(|ui| ui.settings.answers.switch.waiting == 0);
    let handle = live.window.state.app.take();
    press_switch(&mut live);
    assert!(!is_switch_on(&live) && stored(&live).is_on, "it waits");
    live.window
        .update(|ui, tx| ui.saved(Request::AnswersOn, true, tx));
    live.draw();
    assert!(!is_switch_on(&live) && live.says(messages::OFF_NOT_SAVED));

    live.window.state.app = handle;
    press_switch(&mut live);
    live.wait(|ui| ui.settings.answers.switch.waiting == 0);
    assert!(is_switch_on(&live) && !live.says(messages::OFF_NOT_SAVED));
}

#[test]
fn the_style_is_saved_and_the_projects_are_one_click_away() {
    let mut live = Live::open();
    reveal(&mut live, "answer-style");
    live.window.click_by_role("combobox", "Style");
    live.window.resolve_popup(Some("Casual")).unwrap();
    live.wait(|ui| ui.settings.answers.style.waiting == 0);
    assert_eq!(live.control("Style").0, "Casual");
    assert_eq!(stored(&live).style, SpeakingStyle::Casual);

    reveal(&mut live, "open-library");
    live.window.click_by_role("button", "Open Library");
    live.draw();
    assert!(live.window.state.library_window.is_some());
}

#[test]
fn return_and_leaving_the_field_save_the_instruction() {
    let mut live = Live::open();
    type_instruction(&mut live, " Keep it ");
    type_instruction(&mut live, "short.");
    assert_eq!(stored(&live).instruction.as_str(), "", "not while typing");
    live.window.key(KeyEvent::from(Key::Enter));
    wait_until_stored(&mut live, "Keep it short.");
    assert_eq!(focused(&live.window).as_deref(), Some(FIELD));

    live.window
        .key(KeyEvent::from(Key::Text(" I speak slowly.".into())));
    live.window.key(KeyEvent::from(Key::Tab));
    wait_until_stored(&mut live, "Keep it short. I speak slowly.");

    type_instruction(&mut live, "x");
    let with_x = live.window.state.settings.answers.draft.as_ref().unwrap();
    let with_x = one_line(&with_x.text);
    live.window.window_focus(false);
    wait_until_stored(&mut live, &with_x);
}

#[test]
fn escape_brings_the_saved_instruction_back() {
    let mut live = Live::open();
    type_instruction(&mut live, "Keep it short.");
    live.window.key(KeyEvent::from(Key::Enter));
    wait_until_stored(&mut live, "Keep it short.");
    live.window.key(KeyEvent::from(Key::Text(" No.".into())));
    live.window.key(KeyEvent::from(Key::Escape));
    live.draw();
    assert!(live.says("Keep it short."));
    assert_eq!(focused(&live.window).as_deref(), Some(FIELD));
    live.window.update(|ui, _| {
        ui.quit();
    });
    assert_eq!(stored(&live).instruction.as_str(), "Keep it short.");
}

#[test]
fn a_long_instruction_stays_in_the_field_with_the_reason() {
    let mut live = Live::open();
    let long = "a".repeat(ANSWER_INSTRUCTION + 1);
    type_instruction(&mut live, &long);
    live.window.key(KeyEvent::from(Key::Enter));
    live.draw();
    assert!(live.says(TOO_LONG) && live.says(&long));
    live.window.key(KeyEvent::from(Key::Backspace));
    live.window.key(KeyEvent::from(Key::Enter));
    wait_until_stored(&mut live, &long[1..]);
    live.wait(|ui| ui.settings.answers.instruction_problem.is_none());
    assert!(!live.says(TOO_LONG));
}

#[test]
fn quit_saves_an_instruction_that_is_still_in_the_field() {
    let mut live = Live::open();
    type_instruction(&mut live, "Keep it short.");
    live.window.update(|ui, _| {
        ui.quit();
    });
    assert_eq!(stored(&live).instruction.as_str(), "Keep it short.");
}

#[test]
fn a_long_page_scrolls_and_the_keyboard_reaches_its_end() {
    let mut window = window(saved_ui(), crate::settings::view, SIZE, LIGHT);
    assert!(window.content_height() <= SIZE.1);
    let mut seen = Vec::new();
    while seen.last().is_none_or(|last| last != "open-library") {
        window.key(KeyEvent::from(Key::Tab));
        settle(&mut window);
        let key = focused(&window).unwrap();
        assert!(!seen.contains(&key), "{key} again, and never the end");
        let [_, y, _, height] = element(&window, &key).unwrap().rect;
        assert!(y >= 0.0 && y + height <= SIZE.1, "{key} is out of sight");
        seen.push(key);
    }
    assert!(seen.iter().any(|it| it == FIELD));
}

fn answers_only(ui: &Ui, cx: &mut Cx<Ui>) -> El {
    let colors = Colors::of(cx);
    col()
        .w_full()
        .padding(24.0)
        .gap(18.0)
        .fill(colors.window)
        .child(view(ui, &colors))
}

fn turned_on() -> Ui {
    let mut ui = saved_ui();
    ui.look_for_claude_code();
    let answers = &mut state(&mut ui).preferences.answers;
    answers.is_on = true;
    answers.style = SpeakingStyle::Professional;
    answers.instruction = "Keep it short. I speak slowly.".into();
    ui
}

fn turned_off() -> Ui {
    let mut ui = turned_on();
    state(&mut ui).preferences.answers.is_on = false;
    ui
}

fn without_claude_code() -> Ui {
    let mut ui = turned_on();
    ui.has_claude_code = || false;
    ui.look_for_claude_code();
    ui.settings.answers.style.failed = true;
    ui.settings.answers.switch.failed = true;
    ui.settings.answers.instruction_problem = Some(TOO_LONG);
    ui
}

#[test]
fn the_group_shows_the_style_and_whether_claude_code_is_there() {
    const PLACE: (f32, f32) = (SIZE.0, 460.0);
    type Case = (&'static str, fn() -> Ui, &'static str, &'static str);
    let states: [Case; 3] = [
        ("off", turned_off, "Installed", "Not installed"),
        ("ready", turned_on, "Installed", "Not installed"),
        (
            "problems",
            without_claude_code,
            "Not installed",
            "Installed",
        ),
    ];
    for (name, make, said, not_said) in states {
        for look in LOOKS {
            let window = window(make(), answers_only, PLACE, look);
            assert_nothing_is_cut(&window, PLACE.0);
            let shown = words(&window);
            let says = |it: &str| shown.iter().any(|word| word == it);
            assert!(says("Professional"));
            assert!(says(said) && !says(not_said));
        }
        picture(
            &format!("settings-answers-{name}"),
            answers_only,
            PLACE,
            make,
        );
    }
}

#[test]
fn a_failure_stays_while_changes_that_were_made_before_it_work() {
    let mut saves = Saves {
        waiting: 3,
        ..Saves::default()
    };
    for failed in [true, false, false] {
        saves.finished(failed);
        assert!(saves.failed);
    }
    saves.waiting += 1;
    saves.finished(false);
    assert!(!saves.failed, "a try after it worked");
}
