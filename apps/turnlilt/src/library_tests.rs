use std::sync::mpsc;
use std::time::{Duration, Instant};

use rune::Runtime;
use turnlilt_core::notes::NoteId;
use turnlilt_core::session::Phase;

use super::*;
use crate::capture::OpenCore;
use crate::testing::{app, app_with_workers, recording_core, until};

fn after(profile: &std::path::Path, count: usize) -> Runtime<Ui> {
    let core = recording_core(profile);
    for number in 1..=count {
        core.stop_meeting();
        until(&core, |state| {
            state.meeting.phase == Phase::Idle && state.meeting.outcome.is_some()
        });
        if number < count {
            record(&core);
        }
    }
    app(core)
}

fn record(core: &OpenCore) {
    core.start_meeting(crate::sample::destination(None).setup);
    until(core, |state| state.meeting.phase == Phase::Recording);
}

fn name(app: &mut Runtime<Ui>, what: Named, name: &str) {
    app.update(|ui, tx| {
        ui.start_naming(WindowId::Library, what, tx);
        ui.type_name(name);
        ui.save_name(tx);
    });
}

fn stored(app: &Runtime<Ui>) -> Vec<NoteSummary> {
    app.state.core.as_ref().unwrap().notes().unwrap()
}

#[test]
fn a_meeting_is_listed_filed_renamed_and_deleted() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = after(profile.path(), 2);
    assert_eq!(app.state.library.notes.len(), 2, "listed without a restart");
    let id = app.state.library.notes[0].id;

    name(&mut app, Named::NewProject, "  Hội thảo ");
    let project = app.state.library.projects[0].id;
    assert_eq!(app.state.library.project_name(project), Some("Hội thảo"));
    assert_eq!(app.state.library.place, Place::Project(project));
    app.update(|ui, tx| ui.move_note(WindowId::Library, id, Some(project), tx));
    assert_eq!(app.state.library.shown.len(), 1, "the page has it at once");
    name(&mut app, Named::Row(id), "Rollout");
    assert_eq!(
        app.state.library.note(id).unwrap().title.as_str(),
        "Rollout"
    );

    app.update(|ui, tx| {
        ui.ask_to_delete(WindowId::Library, Doomed::Project(project));
        ui.answer_delete(true, tx);
    });
    assert_eq!(app.state.library.place, Place::Home);
    let kept = app.state.library.note(id).expect("the project's meeting");
    assert_eq!(kept.project, None);

    for (confirmed, left) in [(false, 2), (true, 1)] {
        app.update(|ui, tx| {
            ui.ask_to_delete(WindowId::Library, Doomed::Note(id));
            ui.answer_delete(confirmed, tx);
        });
        assert_eq!(
            (stored(&app).len(), app.state.library.notes.len()),
            (left, left)
        );
    }
}

#[test]
fn changes_and_reads_do_not_wait_for_each_other() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = app_with_workers(profile.path());
    let mut begin = |changes: bool, job: Box<dyn FnOnce() + Send>| {
        app.update(|ui, tx| match changes {
            true => ui.change(tx, |_| job(), |_, (), _| {}),
            false => ui.read(tx, |_| job(), |_, (), _| {}),
        });
    };
    for change_hangs in [true, false] {
        let (go_on, wait) = mpsc::channel::<()>();
        let (starts, started) = mpsc::channel();
        let hang = move || {
            starts.send(()).unwrap();
            let _ = wait.recv();
        };
        begin(change_hangs, Box::new(hang));
        started.recv().unwrap();
        let (done, finished) = mpsc::channel();
        begin(!change_hangs, Box::new(move || done.send(()).unwrap()));
        let answer = finished.recv_timeout(Duration::from_secs(20));
        assert!(answer.is_ok(), "waits, change hangs: {change_hangs}");
        drop(go_on);
    }
}

#[test]
fn a_name_that_cannot_be_is_told_and_stays_to_be_changed() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = after(profile.path(), 1);
    name(&mut app, Named::NewProject, "Mobile App");
    let too_long = "x".repeat(61);
    for wrong in ["mobile app", "", too_long.as_str()] {
        name(&mut app, Named::NewProject, wrong);
        assert!(app.state.naming.is_some(), "it can be corrected");
        assert_eq!(app.state.library.projects.len(), 1);
    }
    app.update(|ui, tx| {
        ui.type_name("Hiring");
        ui.save_name(tx);
    });
    assert!(app.state.naming.is_none());
    assert_eq!(app.state.library.projects.len(), 2);
}

#[test]
fn a_meeting_that_records_cannot_be_deleted() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = app(recording_core(profile.path()));
    let id = app.state.library.notes[0].id;
    let menu = note_menu(&app.state.library, id);
    assert!(!menu.find(DELETE).unwrap().is_enabled());
    let answer_a_question_from_before_the_meeting = |ui: &mut Ui, tx: &mut Tx| {
        ui.ask_to_delete(WindowId::Library, Doomed::Note(id));
        ui.answer_delete(true, tx);
    };
    app.update(answer_a_question_from_before_the_meeting);
    assert_eq!(app.state.library.problem(), Some(IN_USE));
    assert_eq!(stored(&app).len(), 1);
}

#[test]
fn a_deleted_note_leaves_the_note_window_and_the_newest_one_stays() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = after(profile.path(), 2);
    let [newest, older] = [0, 1].map(|at| app.state.library.notes[at].id);
    let core = app.state.core.as_ref().unwrap().share();
    app.update(|ui, tx| {
        ui.note.opened(core.note(&newest).map(Some));
        ui.open_stored(WindowId::Library, older, None, tx);
        assert!(ui.note.shows(older) && !ui.note.shows(newest));
        ui.ask_to_delete(WindowId::Note, Doomed::Note(older));
        ui.answer_delete(true, tx);
    });
    assert!(app.state.note.shows(newest) && app.state.note.saved().is_some());
}

#[test]
fn a_search_finds_titles_without_accents_and_an_old_answer_counts_for_nothing() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = after(profile.path(), 1);
    let id = app.state.library.notes[0].id;
    name(&mut app, Named::Row(id), "Đánh giá thiết kế");
    app.update(|ui, tx| {
        ui.library.query = TextEdit::new("danh GIA");
        ui.search(tx);
    });
    assert_eq!(app.state.library.hits, [Hit::Note(0)]);
    app.update(|ui, tx| ui.open_hit(Hit::Note(0), tx));
    assert!(app.state.note.shows(id));

    app.update(|ui, tx| {
        ui.library.query = TextEdit::new("nothing has this");
        ui.search(tx);
    });
    assert!(app.state.library.hits.is_empty() && app.state.library.found.is_some());
    app.update(|ui, _| ui.clear_search());
    assert!(app.state.library.found.is_none());
}

#[test]
fn a_file_has_the_note_and_a_failure_is_told() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = after(profile.path(), 1);
    let file = profile.path().join("note.txt");
    let nowhere = profile.path().join("missing").join("note.txt");
    app.update(|ui, tx| ui.write_export(file.clone(), "Một.\n".into(), tx));
    assert_eq!(std::fs::read_to_string(file).unwrap(), "Một.\n");
    assert_eq!(app.state.library.problem(), None);
    app.update(|ui, tx| ui.write_export(nowhere, "Một.\n".into(), tx));
    assert!(app.state.library.problem().is_some());
}

#[test]
fn ids_read_the_same_in_menus_and_keys() {
    assert_eq!(hex(&NoteId([0xa1; 16]).0), "a1".repeat(16));
}

#[test]
fn a_result_whose_meeting_was_deleted_says_so_and_leaves_the_list() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = after(profile.path(), 2);
    let [newest, older] = [0, 1].map(|at| app.state.library.notes[at].id);
    app.update(|ui, tx| {
        ui.library.query = TextEdit::new("weekly");
        ui.search(tx);
    });
    let found = app.state.library.found.as_ref().unwrap();
    let hit = found.iter().position(|it| it.note == older).unwrap();
    let unknown_to_the_app = app.state.core.as_ref().unwrap().delete_note(&older);
    unknown_to_the_app.unwrap();
    app.update(|ui, tx| ui.open_hit(Hit::Note(hit), tx));

    let ui = &app.state;
    assert_eq!(ui.library.problem(), Some(GONE));
    assert!(
        ui.note_window.is_none() && !ui.note.shows(older),
        "no empty note"
    );
    assert_eq!(ui.library.notes.len(), 1);
    assert_eq!(ui.library.found.as_ref().map(Vec::len), Some(1));

    app.update(|ui, tx| ui.open_stored(WindowId::Library, newest, None, tx));
    assert!(app.state.note.shows(newest) && app.state.library.problem().is_none());
}

#[test]
fn a_message_that_is_gone_is_not_said_any_more() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = after(profile.path(), 1);
    let id = app.state.library.notes[0].id;
    let unsaid = |app: &Runtime<Ui>| app.state.unsaid.map(|it| it.words);
    type Works = fn(&mut Ui, NoteId, &mut Tx);
    let read_again: Works = |ui, _, tx| {
        ui.library.revision = None;
        ui.follow_library(tx);
    };
    let search_again: Works = |ui, _, tx| {
        ui.library.query = TextEdit::new("weekly");
        ui.search(tx);
    };
    let cases: [(&'static str, Works); 5] = [
        (UNREADABLE, read_again),
        (NOT_FOUND, search_again),
        (GONE, |ui, _, _| ui.go(Place::Home)),
        (GONE, |ui, id, tx| {
            ui.open_stored(WindowId::Library, id, None, tx)
        }),
        (NOT_MOVED, |ui, _, _| {
            ui.show_problem(WindowId::Library, None)
        }),
    ];
    for (problem, works) in cases {
        app.update(|ui, _| ui.show_problem(WindowId::Library, Some(problem)));
        assert_eq!(unsaid(&app), Some(problem));
        app.update(|ui, tx| works(ui, id, tx));
        assert_eq!((app.state.library.problem(), unsaid(&app)), (None, None));
    }
    app.update(|ui, _| {
        ui.show_problem(WindowId::Library, Some(NOT_MOVED));
        ui.say(WindowId::Library, "About a name.");
        ui.show_problem(WindowId::Library, None);
    });
    assert_eq!(unsaid(&app), Some("About a name."), "it still shows");
}

#[test]
fn a_deleted_meeting_is_told_where_it_was_opened_unless_that_window_closes() {
    use WindowId::{Library, Note};
    for (acted, moves_on, tells) in [
        (Library, false, Library),
        (Library, true, Library),
        (Note, false, Library),
        (Note, true, Note),
    ] {
        let profile = tempfile::tempdir().unwrap();
        let mut app = app_with_workers(profile.path());
        app.update(|ui, tx| {
            windows::open(ui, tx, Library);
            windows::open(ui, tx, Note);
        });
        app.frame(0.0);
        app.update(|ui, tx| {
            pick_for_note(ui, acted, NoteId([9; 16]), Some(OPEN), tx);
            if moves_on {
                ui.note.choose(None, None);
            }
        });
        let late = Instant::now() + Duration::from_secs(20);
        while app.state.library.problem().is_none() {
            assert!(Instant::now() < late, "no answer");
            app.frame(0.0);
        }
        app.frame(0.0);
        assert_eq!(app.state.note_window.is_some(), moves_on);
        let unsaid = app.state.unsaid.map(|it| (it.window, it.words));
        assert_eq!(unsaid, Some((tells, GONE)), "{acted:?} {moves_on}");
    }
}
