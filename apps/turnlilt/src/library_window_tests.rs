use std::iter;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use rune::rune_a11y::{Live as Urgency, Role};
use rune::{Ime, Key, KeyEvent, Runtime};
use turnlilt_core::notes::{
    FoundLine, NoteId, Project, ProjectId, Sentence, SessionId, SessionSummary, Source,
};
use turnlilt_core::transcript::SegmentId;

use super::*;
use crate::library::Deleting;
use crate::note_samples::START;
use crate::project_page::Tab;
use crate::testing::{
    LIGHT, LOOKS, Look, View, VoiceOver, assert_message_is_said_once, assert_nothing_is_cut,
    element, focused, picture, recording_core, saved_ui, settle, state, ui, until, window, words,
};

const DAY: i64 = 86_400_000;
const PAYMENTS: ProjectId = ProjectId([1; 16]);
const MOBILE: ProjectId = ProjectId([2; 16]);
const EMPTY: ProjectId = ProjectId([3; 16]);

fn meeting(number: u8, days_ago: i64, title: &str, project: Option<ProjectId>) -> NoteSummary {
    let start = START - days_ago * DAY;
    NoteSummary {
        id: NoteId([number; 16]),
        title: title.into(),
        created_at: start,
        project,
        sessions: vec![SessionSummary {
            id: SessionId([number; 16]),
            state: SessionState::Saved,
            started_at: start,
            ended_at: Some(start + 42 * 60_000),
            saved_ns: 0,
            audio: turnlilt_core::notes::KeptAudio::NotKept,
            missing: Vec::new(),
        }],
    }
}

fn project(id: ProjectId, name: &str) -> Project {
    Project {
        id,
        name: name.into(),
        code: None,
        style: None,
    }
}

fn library() -> Ui {
    let mut ui = ui(Path::new("none"));
    ui.note.offset = Some(0);
    let mut live = meeting(5, 0, "Weekly Sync", Some(PAYMENTS));
    live.sessions[0].state = SessionState::Recording;
    live.sessions[0].ended_at = None;
    ui.library.notes = vec![
        live,
        meeting(4, 3, "Incident follow-up", Some(PAYMENTS)),
        meeting(3, 3, "Release planning", Some(MOBILE)),
        meeting(2, 7, "Weekly Sync · Rollout", Some(PAYMENTS)),
        meeting(1, 7, "Call with Minh", None),
    ];
    ui.library.projects = vec![
        project(PAYMENTS, "Payments Platform"),
        project(MOBILE, "Mobile App"),
        project(EMPTY, "Hiring"),
    ];
    ui.library.is_read = true;
    ui.go(Place::Home);
    ui
}

fn at_place(place: Place) -> Ui {
    let mut ui = library();
    ui.go(place);
    ui
}

fn context() -> Ui {
    let mut ui = at_place(Place::Project(PAYMENTS));
    ui.library.tab = Tab::Context;
    ui.library.projects[0].code = Some("/made-up/payments-platform".into());
    ui.state = saved_ui().state;
    state(&mut ui).meeting.can_start = true;
    ui
}

fn searched() -> Ui {
    let mut ui = library();
    ui.library.query = rune::TextEdit::new("rollout");
    let line = |at: i64, english: &str, vietnamese: Option<&str>| FoundLine {
        session: SessionId([2; 16]),
        sentence: Sentence {
            source: Source::SystemAudio,
            start_ns: at * 1_000_000_000,
            places: vec![turnlilt_core::notes::Place {
                segment: SegmentId(1),
                range: 0..english.len(),
            }],
            english: english.into(),
            vietnamese: vietnamese.map(Into::into),
        },
        english: english
            .match_indices("rollout")
            .map(|(at, it)| at..at + it.len())
            .collect(),
        vietnamese: Vec::new(),
    };
    ui.library.take_found(vec![Found {
        note: NoteId([2; 16]),
        title: "Weekly Sync · Rollout".into(),
        created_at: START - 7 * DAY,
        project: Some(PAYMENTS),
        title_matches: iter::once("Weekly Sync · ".len().."Weekly Sync · Rollout".len()).collect(),
        lines: vec![
            line(
                482,
                "Can we start the rollout everywhere today?",
                Some("Hôm nay mình phát hành ở mọi nơi được không?"),
            ),
            line(494, "I see the risk with a full rollout.", None),
        ],
        has_more: false,
    }]);
    ui
}

fn asks(what: Doomed) -> Ui {
    let mut ui = library();
    ui.deleting = Some(Deleting {
        window: WindowId::Library,
        what,
    });
    ui
}

fn shown(ui: Ui, look: Look) -> Runtime<Ui> {
    let mut shown = window(ui, view, SIZE, look);
    let now = START.unsigned_abs() + 12 * 60_000;
    shown.set_wall_time(UNIX_EPOCH + Duration::from_millis(now));
    settle(&mut shown);
    shown
}

type Case = (&'static str, fn() -> Ui, &'static [&'static str]);

const STATES: [Case; 8] = [
    (
        "library-home",
        library,
        &[
            "Recent",
            "Recording · 12 min",
            "Fri",
            "10:00–10:42 · Mobile App",
            "7 Dec",
            "10:00–10:42",
        ],
    ),
    (
        "library-project",
        || at_place(Place::Project(PAYMENTS)),
        &["Meetings", "11 Dec", "Incident follow-up"],
    ),
    (
        "library-project-context",
        context,
        &[
            "/made-up/payments-platform",
            "Only files that Git tracks. Nothing is read until you click Find Answer.",
            "Same as Settings",
        ],
    ),
    (
        "library-empty-project",
        || at_place(Place::Project(EMPTY)),
        &["No meetings in this project."],
    ),
    (
        "library-empty",
        || {
            let mut ui = ui(Path::new("none"));
            ui.library.is_read = true;
            ui
        },
        &["Your meeting notes appear here."],
    ),
    (
        "library-search",
        searched,
        &[
            "1 meeting",
            "Mon, 7 Dec 2026 · Payments Platform",
            "8:02",
            "Hôm nay mình phát hành ở mọi nơi được không?",
        ],
    ),
    (
        "library-delete-project",
        || asks(Doomed::Project(PAYMENTS)),
        &[
            "Delete “Payments Platform”?",
            "Its 3 meetings stay and move to No Project. Files on your Mac are not touched.",
        ],
    ),
    (
        "library-delete-meeting",
        || asks(Doomed::Note(NoteId([2; 16]))),
        &["Delete “Weekly Sync · Rollout”?"],
    ),
];

#[test]
fn every_page_says_what_is_there_in_every_look() {
    for (name, make, sentences) in STATES {
        for look in LOOKS {
            let window = shown(make(), look);
            assert_nothing_is_cut(&window, SIZE.0);
            let words = words(&window);
            for sentence in sentences {
                assert!(words.iter().any(|it| it == sentence), "{name}: {sentence}");
            }
        }
        picture(name, view, SIZE, make);
    }
}

#[test]
fn the_page_says_that_it_is_empty_only_after_the_first_answer() {
    for is_read in [false, true] {
        let mut ui = ui(Path::new("none"));
        ui.library.is_read = is_read;
        let says_empty = words(&shown(ui, LIGHT))
            .iter()
            .any(|it| it == "Your meeting notes appear here.");
        assert_eq!(says_empty, is_read);
    }
}

#[test]
fn tab_passes_the_list_with_one_press() {
    let mut window = shown(library(), LIGHT);
    let row = |number: u8| format!("note-{}", hex(&[number; 16]));
    let first = row(5);
    window.update(|_, tx| tx.focus(first.clone(), true));
    settle(&mut window);
    window.key(KeyEvent::from(Key::Down));
    settle(&mut window);
    assert_eq!(focused(&window), Some(row(4)));
    window.key(KeyEvent::from(Key::Tab));
    settle(&mut window);
    let after = focused(&window).unwrap_or_default();
    assert!(!after.starts_with("note-"), "{after}");
}

#[test]
fn a_project_and_the_rest_hold_every_meeting_once() {
    let listed = |place| at_place(place).library.shown;
    assert_eq!(listed(Place::Home), [0, 1, 2, 3, 4]);
    let projects = [
        Place::Project(PAYMENTS),
        Place::Project(MOBILE),
        Place::NoProject,
    ];
    let mut all: Vec<_> = projects.into_iter().flat_map(listed).collect();
    all.sort_unstable();
    assert_eq!(all, [0, 1, 2, 3, 4]);
}

#[test]
fn a_place_in_the_sidebar_opens_and_leaves_the_search() {
    let mut window = shown(searched(), LIGHT);
    window.click_by_role("button", "Mobile App");
    settle(&mut window);
    assert_eq!(window.state.library.place, Place::Project(MOBILE));
    let title = element(&window, "title").unwrap().text;
    assert_eq!(title.as_deref(), Some("Mobile App"));
    assert!(window.state.library.query.text.is_empty());
}

#[test]
fn the_question_starts_on_cancel_and_escape_keeps_everything() {
    let mut window = shown(asks(Doomed::Note(NoteId([2; 16]))), LIGHT);
    assert_eq!(focused(&window).as_deref(), Some("cancel"));
    window.key(KeyEvent::from(Key::Escape));
    settle(&mut window);
    assert!(window.state.deleting.is_none() && element(&window, "question").is_none());
}

#[test]
fn what_is_deleted_is_named_before() {
    for (project, detail) in [
        (
            MOBILE,
            "Its meeting stays and moves to No Project. Files on your Mac are not touched.",
        ),
        (
            EMPTY,
            "It has no meetings. Files on your Mac are not touched.",
        ),
    ] {
        let words = words(&shown(asks(Doomed::Project(project)), LIGHT));
        assert!(words.iter().any(|it| it == detail), "{detail}");
    }
}

#[test]
fn a_narrow_window_still_shows_every_word_of_a_page() {
    for (_, make, _) in STATES {
        let mut window = window(make(), view, MIN_SIZE, LIGHT);
        settle(&mut window);
        let [x, _, width, _] = element(&window, "title").unwrap().rect;
        assert!(x >= sidebar::WIDTH && x + width <= MIN_SIZE.0);
    }
}

#[test]
fn escape_keeps_the_name_and_the_keyboard_stays_on_its_row() {
    let mut window = shown(library(), LIGHT);
    for (what, row) in [
        (
            Named::Row(NoteId([2; 16])),
            format!("note-{}", hex(&[2; 16])),
        ),
        (
            Named::Project(MOBILE),
            format!("project-{}", hex(&MOBILE.0)),
        ),
    ] {
        for key in [Key::Escape, Key::Enter] {
            window.update(|ui, tx| ui.start_naming(WindowId::Library, what, tx));
            settle(&mut window);
            assert_eq!(focused(&window).as_deref(), Some("name"));
            if key == Key::Escape {
                window.key(KeyEvent::from(Key::Text("x".into())));
            }
            window.key(KeyEvent::from(key.clone()));
            settle(&mut window);
            assert_eq!(focused(&window), Some(row.clone()), "{key:?}");
            assert!(window.state.naming.is_none() && window.state.library.problem().is_none());
        }
    }
}
#[test]
fn escape_clears_the_search_and_stays_in_its_field() {
    let mut window = shown(searched(), LIGHT);
    window.update(|_, tx| tx.focus("search", true));
    settle(&mut window);
    window.key(KeyEvent::from(Key::Escape));
    settle(&mut window);
    assert!(window.state.library.query.text.is_empty());
    assert_eq!(focused(&window).as_deref(), Some("search"));
}

fn real_library(profile: &Path, title: &str) -> Runtime<Ui> {
    real_window(profile, title, view)
}

fn real_window(profile: &Path, title: &str, view: View) -> Runtime<Ui> {
    let mut ui = ui(profile);
    let core = recording_core(profile);
    core.stop_meeting();
    until(&core, |state| state.meeting.outcome.is_some());
    let id = core.notes().unwrap()[0].id;
    core.rename_note(&id, title).unwrap();
    ui.core = Some(core);
    let mut window = window(ui, view, SIZE, LIGHT);
    window.update(Ui::refresh);
    settle(&mut window);
    window
}

#[test]
fn a_word_that_an_input_method_still_writes_is_searched() {
    let profile = tempfile::tempdir().unwrap();
    let mut window = real_library(profile.path(), "Ngân sách");
    window.update(|_, tx| tx.focus("search", true));
    settle(&mut window);
    for (composed, count) in [("ngân", 1), ("ngang", 0), ("ngân", 1)] {
        window.ime(Ime::Preedit(composed.into(), None, Vec::new()));
        settle(&mut window);
        let found = window.state.library.found.as_ref();
        assert_eq!(found.map(Vec::len), Some(count), "{composed}");
    }
    window.ime(Ime::Preedit(String::new(), None, Vec::new()));
    settle(&mut window);
    assert!(window.state.library.found.is_none(), "nothing is asked");
}

#[test]
fn a_new_project_gets_the_keyboard() {
    let profile = tempfile::tempdir().unwrap();
    let mut window = real_library(profile.path(), "Weekly Sync");
    window.click_by_role("button", "Add Project");
    window.resolve_popup(Some("new")).unwrap();
    settle(&mut window);
    window.key(KeyEvent::from(Key::Text("K".into())));
    window.key(KeyEvent::from(Key::Enter));
    settle(&mut window);
    let project = window.state.library.projects[0].id;
    assert_eq!(
        focused(&window),
        Some(format!("project-{}", hex(&project.0)))
    );
}

#[test]
fn voiceover_says_a_message_of_the_library_once() {
    let message = crate::library::UNREADABLE;
    let mut window = shown(library(), LIGHT);
    assert_message_is_said_once(&mut window, &[message], |ui, shows| {
        ui.show_problem(WindowId::Library, shows.then_some(message));
    });
}

fn assert_wrong_name_is_said_once(window: &mut Runtime<Ui>, at: WindowId, what: Named) {
    let problem = match what {
        Named::NewProject | Named::Project(_) => "Use a name with 1 to 60 characters.",
        Named::Row(_) | Named::Title(_) => "Use a title with 1 to 200 characters.",
    };
    let once = [(Role::Status, Urgency::Polite, problem.to_owned())];
    let mut voiceover = VoiceOver::listen(window);
    for _ in 0..2 {
        window.update(|ui, tx| ui.start_naming(at, what, tx));
        settle(window);
        assert_eq!(voiceover.news(window), [], "{what:?}");
        window.update(|ui, tx| {
            ui.type_name(&"x".repeat(201));
            ui.save_name(tx);
        });
        settle(window);
        assert_eq!(voiceover.news(window), once, "{what:?}");
        window.update(Ui::refresh);
        settle(window);
        assert_eq!(voiceover.news(window), [], "{what:?} is said once");
        window.update(|ui, _| ui.naming = None);
        settle(window);
        assert_eq!(voiceover.news(window), [], "{what:?} is gone");
    }
}

#[test]
fn voiceover_says_once_that_a_name_in_the_library_cannot_be_saved() {
    let profile = tempfile::tempdir().unwrap();
    let mut window = real_library(profile.path(), "Weekly Sync");
    window.update(|ui, tx| {
        let core = ui.core.as_ref().unwrap();
        core.create_project("Hiring").unwrap();
        ui.refresh(tx);
    });
    let project = window.state.library.projects[0].id;
    let note = window.state.library.notes[0].id;
    for what in [Named::NewProject, Named::Project(project), Named::Row(note)] {
        assert_wrong_name_is_said_once(&mut window, WindowId::Library, what);
    }
}

#[test]
fn voiceover_says_once_that_the_title_of_a_note_cannot_be_saved() {
    let profile = tempfile::tempdir().unwrap();
    let mut window = real_window(profile.path(), "Weekly Sync", crate::note_window::view);
    let id = window.state.library.notes[0].id;
    window.update(|ui, _| {
        let note = ui.core.as_ref().unwrap().note(&id);
        ui.note.opened(note.map(Some));
    });
    settle(&mut window);
    assert_wrong_name_is_said_once(&mut window, WindowId::Note, Named::Title(id));
}
