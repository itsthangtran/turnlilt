use super::library::{copy_of, meeting};
use super::*;
use crate::notes::{PROJECT_NAME, ProjectId};
use crate::store::tests::{content, old_store};

const CLIENTS: u128 = 0xaa;
const PAYMENTS: u128 = 0xbb;
const FILED: u128 = 0x0f11;
const LOOSE: u128 = 0x0f12;
const LONGEST: &str = "Chuyển đổi hệ thống thanh toán và đối soát giao dịch ngân hà";
const SHORTENED: &str = "Chuyển đổi hệ thống thanh toán và đối soát giao dịch ngân 2";

fn version_8_with_folders_and_projects() -> TempDir {
    let profile = old_store(8);
    assert_eq!(LONGEST.chars().count(), PROJECT_NAME);
    Connection::open(profile.path().join(DATABASE_FILE))
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO folders VALUES ('{PAYMENTS:032x}', 'space', 'Thanh Toán');
             INSERT INTO notes VALUES
                 ('{FILED:032x}', 'space', 'Filed', 2000, '{PAYMENTS:032x}'),
                 ('{LOOSE:032x}', 'space', 'Loose', 3000, NULL);
             INSERT INTO sessions VALUES
                 ('{FILED:032x}', '{FILED:032x}', 1, 'start', 'saved', 'off', 1, 2, 'stopped'),
                 ('{LOOSE:032x}', '{LOOSE:032x}', 1, 'start', 'saved', 'off', 1, 2, 'stopped');
             INSERT INTO projects VALUES
                 (5, 'THANH TOÁN', '/code/pay', 'professional'),
                 (6, 'thanh toán', '/code/old/pay', 'natural'),
                 (7, 'api', '/code/api', 'natural'),
                 (8, 'API', '/code/old/api', 'casual'),
                 (9, '{LONGEST}', '/code/long', 'natural'),
                 (10, '{LONGEST}', '/code/old/long', 'natural');
             UPDATE preferences SET chosen_project = 8;"
        ))
        .unwrap();
    profile
}

fn assert_all_became_projects(profile: &TempDir) {
    let store = Store::open(profile.path()).unwrap();
    let answers = store.preferences().unwrap().answers;
    let projects: Vec<_> = (answers.projects.iter())
        .map(|it| {
            let code = it.code.as_ref().unwrap().to_str().unwrap();
            (it.name.as_str(), code, it.style.unwrap())
        })
        .collect();
    use crate::answers::SpeakingStyle::{Casual, Natural, Professional};
    let expected = [
        ("Clients", "/code/clients", Casual),
        ("Thanh Toán", "/code/pay", Professional),
        ("thanh toán 2", "/code/old/pay", Natural),
        ("api", "/code/api", Natural),
        ("API 2", "/code/old/api", Casual),
        (LONGEST, "/code/long", Natural),
        (SHORTENED, "/code/old/long", Natural),
    ];
    assert_eq!(projects, expected);
    assert_eq!(answers.chosen, Some(answers.projects[4].id));
    let folders = [CLIENTS, PAYMENTS].map(|id| ProjectId(id.to_be_bytes()));
    assert_eq!([answers.projects[0].id, answers.projects[1].id], folders);

    drop(store);
    let notes = "SELECT group_concat(title || ' ' || coalesce(project_id, 'nowhere'), ', ')
                 FROM (SELECT title, project_id FROM notes ORDER BY rowid)";
    assert_eq!(
        text(profile.path(), notes),
        format!("Weekly {CLIENTS:032x}, Filed {PAYMENTS:032x}, Loose nowhere")
    );
    let tables = "SELECT count(*) || '' FROM sqlite_schema WHERE sql LIKE '%folder%'";
    assert_eq!(text(profile.path(), tables), "0");
    assert_eq!(
        text(
            profile.path(),
            "SELECT max(\"table\") FROM pragma_foreign_key_check"
        ),
        ""
    );
}

#[test]
fn folders_and_projects_become_one_list() {
    let old = version_8_with_folders_and_projects();
    let before = content(&old.path().join(DATABASE_FILE));
    assert_all_became_projects(&old);
    let backup = old.path().join(format!("{DATABASE_FILE}.v8-backup"));
    assert_eq!(content(&backup), before);
}

#[test]
fn a_failure_at_every_step_of_joining_them_changes_nothing() {
    let old = version_8_with_folders_and_projects();
    let before = content(&old.path().join(DATABASE_FILE));
    let mut failures = 0;
    for step in 0.. {
        let profile = copy_of(&old);
        PLAN.set(Some((step, Mode::Fail)));
        let opened = Store::open(profile.path());
        PLAN.set(None);
        match opened {
            Err(error) if error.code() == ErrorCode::StoreMigrationFailed => {}
            _ => break,
        }
        failures += 1;
        assert_eq!(content(&profile.path().join(DATABASE_FILE)), before);
        assert_all_became_projects(&profile);
    }
    let (statements, added, with_code, chosen) = (9, 5, 7, 1);
    assert_eq!(failures, statements + added + with_code + chosen);
}

#[test]
fn names_that_look_the_same_are_one_and_the_chosen_project_takes_the_meetings() {
    const PAY: &str = "Thanh toa\u{301}n";
    for (chosen, codes) in [
        ("6", ["/code/second", "/code/first"]),
        ("5", ["/code/first", "/code/second"]),
        ("NULL", ["/code/first", "/code/second"]),
    ] {
        let profile = old_store(8);
        Connection::open(profile.path().join(DATABASE_FILE))
            .unwrap()
            .execute_batch(&format!(
                "INSERT INTO folders VALUES
                     ('{PAYMENTS:032x}', 'space', 'Thanh To\u{e1}n'),
                     ('{FILED:032x}', 'space', '{PAY}');
                 UPDATE notes SET folder_id = '{PAYMENTS:032x}';
                 UPDATE preferences SET chosen_project = NULL;
                 DELETE FROM projects;
                 INSERT INTO projects VALUES
                     (5, '{PAY}', '/code/first', 'natural'),
                     (6, 'THANH TOA\u{301}N', '/code/second', 'natural');
                 UPDATE preferences SET chosen_project = {chosen};"
            ))
            .unwrap();
        let store = Store::open(profile.path()).unwrap();
        let answers = store.preferences().unwrap().answers;
        let [_, filed, second_folder, other] = &answers.projects[..] else {
            panic!("{:?}", answers.projects)
        };
        assert_eq!(filed.id, ProjectId(PAYMENTS.to_be_bytes()));
        assert_eq!(filed.name.as_str(), "Thanh To\u{e1}n");
        assert_eq!(second_folder.name.as_str(), "Thanh to\u{e1}n 2");
        assert_eq!(second_folder.code, None);
        assert!(other.name.as_str().ends_with(" 3"));
        let found = [filed, other].map(|it| it.code.as_ref().unwrap().to_str().unwrap());
        assert_eq!(found, codes, "{chosen}");
        let expected = (chosen != "NULL").then_some(filed.id);
        assert_eq!(answers.chosen, expected);
        drop(store);
        let place = text(profile.path(), "SELECT project_id FROM notes");
        assert_eq!(place, format!("{PAYMENTS:032x}"));
    }
}

#[test]
fn a_damaged_reference_stops_the_upgrade() {
    let old = old_store(8);
    Connection::open(old.path().join(DATABASE_FILE))
        .unwrap()
        .execute_batch("PRAGMA foreign_keys = OFF; UPDATE notes SET folder_id = 'gone';")
        .unwrap();
    let before = content(&old.path().join(DATABASE_FILE));
    let opened = Store::open(old.path());
    assert_eq!(code(opened), ErrorCode::StoreMigrationFailed);
    assert_eq!(content(&old.path().join(DATABASE_FILE)), before);
}

#[test]
fn a_new_meeting_goes_to_the_chosen_project_and_a_resumed_one_stays() {
    let profile = TempDir::new().unwrap();
    let mut store = Store::open(profile.path()).unwrap();
    let place = |store: &Store| store.notes().unwrap()[0].project;
    meeting(&mut store, "before any project");
    assert_eq!(place(&store), None);
    let [first, second] = ["First", "Second"].map(|name| store.create_project(name).unwrap().0);
    store.choose_project(Some(first), false).unwrap();
    let note = sessions::NoteId::from(meeting(&mut store, "Weekly"));
    assert_eq!(place(&store), Some(first));
    store.choose_project(Some(second), false).unwrap();
    let resume = Origin::Resume { note: &note };
    store.create_attempt(resume, &BOTH, T0).unwrap();
    assert_eq!(place(&store), Some(first));
}

#[test]
fn moving_the_live_note_chooses_its_project_and_moving_another_does_not() {
    let (_profile, mut store, session) = recording(KeepAudio::Off);
    let live = store.notes().unwrap()[0].id;
    let (project, _) = store.create_project("Payments").unwrap();
    let chosen = |store: &Store| store.preferences().unwrap().answers.chosen;
    PLAN.set(Some((1, Mode::Fail)));
    let failed = code(store.move_note(&live, Some(project), true));
    assert_eq!(failed, ErrorCode::StoreWriteFailed);
    let place = store.notes().unwrap()[0].project;
    assert_eq!((place, chosen(&store)), (None, None));
    store.move_note(&live, Some(project), true).unwrap();
    assert_eq!(chosen(&store), Some(project));
    store.move_note(&live, None, true).unwrap();
    assert_eq!(chosen(&store), None);
    store
        .finalize(
            &session,
            &end(&[(Source::Mic, 0), (Source::System, 0)]),
            false,
        )
        .unwrap();
    begin(&mut store);
    store.move_note(&live, Some(project), true).unwrap();
    assert_eq!(chosen(&store), None, "another meeting records");
}

#[test]
fn a_failed_choice_moves_no_note() {
    let (_profile, mut store, _session) = recording(KeepAudio::Off);
    let (project, _) = store.create_project("Payments").unwrap();
    let state = |store: &Store| (store.notes().unwrap(), store.preferences().unwrap());
    let before = state(&store);
    for step in 0..2 {
        PLAN.set(Some((step, Mode::Fail)));
        let failed = code(store.choose_project(Some(project), true));
        assert_eq!(failed, ErrorCode::StoreWriteFailed);
        assert_eq!(state(&store), before);
    }
    let unknown = store.choose_project(Some(ProjectId([7; 16])), true);
    assert_eq!(code(unknown), ErrorCode::NotFound);
    assert_eq!(state(&store), before);
    store.choose_project(Some(project), true).unwrap();
    assert_eq!(store.notes().unwrap()[0].project, Some(project));
}
