use std::fs;

use rune::Cx;
use turnlilt_core::Core;

use super::*;
use crate::settings::SIZE;
use crate::settings::tests::Live;
use crate::testing::{
    LIGHT, LOOKS, assert_nothing_is_cut, element, focused, picture, saved_ui, settle, state,
    window, words,
};

const FIELD: &str = "instruction";

struct Folders(tempfile::TempDir);

impl Folders {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn add(&self, live: &mut Live, name: &str) -> String {
        let folder = self.0.path().join(name);
        fs::create_dir(&folder).unwrap();
        live.window
            .update(|ui, _| ui.add_project(folder.canonicalize().unwrap()));
        live.wait(|ui| ui.settings.answers.projects.waiting == 0);
        self.label(name)
    }

    fn label(&self, name: &str) -> String {
        let folder = self.0.path().canonicalize().unwrap().join(name);
        format!("{name}, {}", folder.display())
    }
}

fn is_selected(live: &Live, label: &str) -> bool {
    let tree = live.window.accessibility_tree();
    let mut nodes = tree.nodes.iter().map(|(_, node)| node);
    let node = nodes.find(|node| node.label() == Some(label)).unwrap();
    node.is_selected() == Some(true)
}

fn reveal(live: &mut Live, key: &str) {
    live.window.update(|_, tx| tx.scroll_into_view(key));
    live.draw();
}

fn pick(live: &mut Live, role: &str, name: &str, item: &str) {
    let control = live.window.find_by_role(role, name).unwrap();
    reveal(live, &control.key.unwrap());
    live.window.click_by_role(role, name);
    live.window.resolve_popup(Some(item)).unwrap();
    live.wait(|ui| {
        let answers = &ui.settings.answers;
        answers.projects.waiting + answers.new_style.waiting == 0
    });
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
fn the_menu_of_a_project_chooses_and_removes_it() {
    let folders = Folders::new();
    let mut live = Live::open();
    let parcel = folders.add(&mut live, "parcel-tracker");
    let website = folders.add(&mut live, "website");
    assert!(is_selected(&live, &website), "the newest is chosen");
    assert!(!is_selected(&live, &parcel));

    pick(&mut live, "button", &parcel, USE);
    assert!(is_selected(&live, &parcel));
    assert!(!is_selected(&live, &website));
    assert_eq!(
        stored(&live).project().unwrap().name.as_str(),
        "parcel-tracker"
    );

    pick(&mut live, "button", &parcel, REMOVE);
    assert!(live.window.find_by_role("button", &parcel).is_err());
    assert!(is_selected(&live, &website), "the next is chosen");
    assert_eq!(focused(&live.window).as_deref(), Some("add-project"));
    assert!(folders.0.path().join("parcel-tracker").is_dir());
}

#[test]
fn each_project_has_its_own_style_and_a_new_one_begins_with_the_chosen_style() {
    let folders = Folders::new();
    let mut live = Live::open();
    folders.add(&mut live, "website");
    pick(&mut live, "combobox", "Style for new projects", "Casual");
    folders.add(&mut live, "billing");
    pick(&mut live, "combobox", "Style for website", "Professional");
    let style = |live: &Live, name: &str| live.control(&format!("Style for {name}")).0;
    assert_eq!(style(&live, "website"), "Professional");
    assert_eq!(style(&live, "billing"), "Casual");
    assert_eq!(style(&live, "new projects"), "Casual");
    let styles: Vec<_> = stored(&live).projects.iter().map(|it| it.style).collect();
    assert_eq!(styles, [SpeakingStyle::Professional, SpeakingStyle::Casual]);
}

#[test]
fn a_folder_that_is_gone_is_a_problem_until_a_change_works() {
    let folders = Folders::new();
    let mut live = Live::open();
    let gone = folders.0.path().join("gone");
    live.window.update(|ui, _| ui.add_project(gone));
    live.wait(|ui| ui.settings.answers.projects.waiting == 0);
    assert!(live.says(messages::PROJECTS_NOT_SAVED));
    assert!(stored(&live).projects.is_empty());
    folders.add(&mut live, "website");
    assert!(!live.says(messages::PROJECTS_NOT_SAVED));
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

fn many_projects() -> Ui {
    let profile = tempfile::tempdir().unwrap();
    let core = Core::open(profile.path()).unwrap();
    for index in 0..6 {
        let folder = profile.path().join(format!("project-{index}"));
        fs::create_dir(&folder).unwrap();
        core.add_project(&folder).unwrap();
    }
    let mut ui = saved_ui();
    ui.state = Some(core.state());
    ui
}

#[test]
fn a_long_page_scrolls_and_the_keyboard_reaches_its_end() {
    let mut window = window(many_projects(), crate::settings::view, SIZE, LIGHT);
    assert!(window.content_height() <= SIZE.1);
    let mut seen = Vec::new();
    while seen.last().is_none_or(|last| last != FIELD) {
        window.key(KeyEvent::from(Key::Tab));
        settle(&mut window);
        let key = focused(&window).unwrap();
        assert!(!seen.contains(&key), "{key} again, and never the field");
        let [_, y, _, height] = element(&window, &key).unwrap().rect;
        assert!(y >= 0.0 && y + height <= SIZE.1, "{key} is out of sight");
        seen.push(key);
    }
    let count = |prefix| seen.iter().filter(|it| it.starts_with(prefix)).count();
    assert_eq!((count("project-"), count("style-")), (6, 6));
}

fn answers_only(ui: &Ui, cx: &mut Cx<Ui>) -> El {
    let colors = Colors::of(cx);
    col()
        .w_full()
        .padding(24.0)
        .gap(18.0)
        .fill(colors.window)
        .children(view(ui, &colors))
}

fn two_projects() -> Ui {
    let mut ui = saved_ui();
    ui.look_for_claude_code();
    let home = std::env::home_dir().unwrap();
    let project = |id, name: &str, style| Project {
        id: ProjectId(id),
        name: name.into(),
        folder: home.join("Projects").join(name),
        style,
    };
    state(&mut ui).preferences.answers = AnswerSettings {
        is_on: true,
        projects: vec![
            project(1, "parcel-tracker", SpeakingStyle::Professional),
            project(2, "website", SpeakingStyle::Natural),
        ],
        chosen: Some(ProjectId(1)),
        new_style: SpeakingStyle::Natural,
        instruction: "Keep it short. I speak slowly.".into(),
    };
    ui
}

fn turned_off() -> Ui {
    let mut ui = two_projects();
    state(&mut ui).preferences.answers.is_on = false;
    ui
}

fn without_claude_code() -> Ui {
    let mut ui = two_projects();
    ui.has_claude_code = || false;
    ui.look_for_claude_code();
    ui.settings.answers.projects.failed = true;
    ui.settings.answers.new_style.failed = true;
    ui.settings.answers.switch.failed = true;
    ui.settings.answers.instruction_problem = Some(TOO_LONG);
    ui
}

#[test]
fn the_groups_show_the_folder_from_home_and_whether_claude_code_is_there() {
    const PLACE: (f32, f32) = (SIZE.0, 560.0);
    type Case = (&'static str, fn() -> Ui, &'static str, &'static str);
    let states: [Case; 3] = [
        ("off", turned_off, "Installed", "Not installed"),
        ("ready", two_projects, "Installed", "Not installed"),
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
            assert!(says("~/Projects/parcel-tracker"));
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
fn only_what_is_below_home_gets_the_short_form() {
    let home = Path::new("/homes/me");
    for (folder, expected) in [
        ("/homes/me/Projects/web", "~/Projects/web"),
        ("/homes/me", "~"),
        ("/homes/melanie/web", "/homes/melanie/web"),
        ("/work", "/work"),
    ] {
        assert_eq!(with_tilde_for_home(Path::new(folder), Some(home)), expected);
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
