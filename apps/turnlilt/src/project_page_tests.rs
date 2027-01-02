use std::fs;

use rune::Runtime;
use turnlilt_core::session::NoteId;

use super::*;
use crate::capture::{OpenCore, open_core};
use crate::launch::{LaunchOptions, Sound};
use crate::library_window::{SIZE, view};
use crate::sample::Outages;
use crate::testing::{LIGHT, app, element, recording_core, settle, ui, until, window, words};

struct Places {
    profile: tempfile::TempDir,
    code: tempfile::TempDir,
}

impl Places {
    fn new() -> Self {
        let code = tempfile::tempdir().unwrap();
        for name in ["parcel-tracker", "website"] {
            fs::create_dir(code.path().join(name)).unwrap();
        }
        Self {
            profile: tempfile::tempdir().unwrap(),
            code,
        }
    }

    fn code(&self, name: &str) -> PathBuf {
        self.code.path().canonicalize().unwrap().join(name)
    }

    fn core(&self) -> OpenCore {
        let options = LaunchOptions {
            profile: self.profile.path().to_owned(),
            sound: Sound::MadeUp,
        };
        open_core(&options, Outages::default()).unwrap()
    }
}

fn add(app: &mut Runtime<Ui>, folder: PathBuf) {
    app.update(|ui, tx| ui.use_code(WindowId::Library, CodeFor::ANewProject, folder, tx));
}

fn chosen(app: &Runtime<Ui>) -> Option<ProjectId> {
    let core = app.state.core.as_ref().unwrap();
    core.preferences().unwrap().answers.chosen
}

fn project_of(app: &Runtime<Ui>, note: NoteId) -> Option<ProjectId> {
    let notes = app.state.core.as_ref().unwrap().notes().unwrap();
    notes.iter().find(|it| it.id == note).unwrap().project
}

fn page_of(core: OpenCore, project: ProjectId) -> Runtime<Ui> {
    let mut ui = ui(Path::new("none"));
    ui.core = Some(core);
    let mut window = window(ui, view, SIZE, LIGHT);
    window.update(|ui, tx| {
        ui.refresh(tx);
        ui.go(Place::Project(project));
    });
    settle(&mut window);
    window
}

fn press(window: &mut Runtime<Ui>, name: &str) {
    window.click_by_role("button", name);
    settle(window);
}

fn says(window: &Runtime<Ui>, sentence: &str) -> bool {
    words(window).iter().any(|it| it == sentence)
}

#[test]
fn a_code_folder_makes_a_project_and_only_the_first_one_is_chosen() {
    let places = Places::new();
    let mut app = app(places.core());
    add(&mut app, places.code("parcel-tracker"));
    let first = app.state.library.projects[0].clone();
    assert_eq!(first.name.as_str(), "parcel-tracker");
    assert_eq!(first.code, Some(places.code("parcel-tracker")));
    assert_eq!(app.state.library.place, Place::Project(first.id));
    assert_eq!(chosen(&app), Some(first.id));

    add(&mut app, places.code("website"));
    assert_eq!(app.state.library.projects.len(), 2);
    assert_ne!(app.state.library.place, Place::Project(first.id));
    assert_eq!(chosen(&app), Some(first.id), "the user chose no other");
}

#[test]
fn a_first_project_leaves_a_meeting_that_records_alone() {
    let places = Places::new();
    let mut app = app(recording_core(places.profile.path()));
    let note = app.state.library.notes[0].id;
    add(&mut app, places.code("website"));
    assert_eq!((chosen(&app), project_of(&app, note)), (None, None));
}

#[test]
fn code_belongs_to_one_project_and_the_message_goes_with_the_page() {
    let places = Places::new();
    let mut app = app(places.core());
    add(&mut app, places.code("website"));
    let website = app.state.library.projects[0].id;
    add(&mut app, places.code("website"));
    assert_eq!(app.state.library.projects.len(), 1);
    assert_eq!(app.state.library.problem(), Some(CODE_TAKEN));
    app.update(|ui, _| ui.go(Place::Project(website)));
    assert_eq!(app.state.library.problem(), None);
    add(&mut app, places.code("gone"));
    assert_eq!(app.state.library.problem(), Some(NOT_A_FOLDER));
}

#[test]
fn start_on_the_page_records_into_that_project() {
    let places = Places::new();
    let core = places.core();
    let other = core.create_project("Hiring").unwrap();
    let website = core.create_project("Website").unwrap();
    core.choose_project(Some(other)).unwrap();
    let share = core.share();
    let mut window = page_of(core, website);
    window.state.options.sound = Sound::MadeUp;
    press(&mut window, "Start Meeting");
    until(&share, |state| state.meeting.phase == Phase::Recording);
    window.update(Ui::refresh);
    settle(&mut window);
    assert_eq!(chosen(&window), Some(website));
    assert_eq!(share.notes().unwrap()[0].project, Some(website));
    let start = window.find_by_role("button", "Start Meeting").unwrap();
    assert!(start.disabled, "a meeting records already");
}

#[test]
fn the_note_of_the_meeting_and_its_questions_change_the_project_together() {
    let places = Places::new();
    let core = recording_core(places.profile.path());
    let website = core.create_project("Website").unwrap();
    let hiring = core.create_project("Hiring").unwrap();
    let mut app = app(core);
    let note = app.state.library.notes[0].id;
    app.update(|ui, tx| ui.move_note(WindowId::Library, note, Some(website), tx));
    assert_eq!(
        (chosen(&app), project_of(&app, note)),
        (Some(website), Some(website))
    );

    let core = app.state.core.as_ref().unwrap().share();
    core.stop_meeting();
    until(&core, |state| state.meeting.outcome.is_some());
    app.update(Ui::refresh);
    app.update(|ui, tx| ui.move_note(WindowId::Library, note, Some(hiring), tx));
    assert_eq!(project_of(&app, note), Some(hiring));
    assert_eq!(chosen(&app), Some(website), "an old note chooses nothing");
}

#[test]
fn the_context_shows_and_changes_the_code_and_the_style() {
    let places = Places::new();
    let core = places.core();
    let id = core.create_project("Website").unwrap();
    let mut window = page_of(core, id);
    press(&mut window, "Context");
    assert!(says(&window, "No code folder") && says(&window, ONLY_TRACKED));
    assert!(window.find_by_role("button", "Remove").is_err());

    let folder = places.code("website");
    let code = CodeFor::Project(id);
    window.update(|ui, tx| ui.use_code(WindowId::Library, code, folder.clone(), tx));
    settle(&mut window);
    assert!(says(&window, folder.to_str().unwrap()) && says(&window, "Change…"));

    window.click_by_role("combobox", "Style");
    let menu = window.popup_menu().unwrap();
    assert_eq!(menu.selected.as_deref(), Some("Same as Settings"));
    window.resolve_popup(Some("Casual")).unwrap();
    settle(&mut window);
    let style = |window: &Runtime<Ui>| window.state.library.projects[0].style;
    assert_eq!(style(&window), Some(SpeakingStyle::Casual));

    press(&mut window, "Remove");
    assert_eq!(window.state.library.projects[0].code, None);
    assert!(folder.is_dir() && says(&window, "No code folder"));
    press(&mut window, "Meetings");
    assert!(says(&window, EMPTY));
    assert!(element(&window, "style").is_none());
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
