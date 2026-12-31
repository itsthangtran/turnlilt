//! Folders, titles, Vietnamese and deleted notes in the store.

use super::transcripts::{hear, segment, transcribing, words};
use super::*;
use crate::captions::{Part, WholeTranslation};
use crate::notes::{FOLDER_NAME, Folder, FolderId, NOTE_TITLE, NoteId, Sentence};
use crate::session::Generation;
use crate::transcript::SegmentId;

const ENGLISH: &str = "We ship the zebra on Friday.";
const VIETNAMESE: &str = "Mình giao con ngựa vằn thứ Sáu.";
const MIC: Source = Source::Mic;
const SYSTEM: Source = Source::System;

/// A translation of parts, each with its segment and the words before it.
fn whole(parts: &[(u64, usize, &str)], vietnamese: &str) -> WholeTranslation {
    let part = |&(segment, before, english): &(u64, usize, &str)| Part {
        segment: SegmentId(segment),
        before,
        english: english.into(),
    };
    WholeTranslation {
        generation: Generation(1),
        parts: parts.iter().map(part).collect(),
        vietnamese: vietnamese.into(),
    }
}

/// Gives translations to the store. Returns how many still wait.
fn give(store: &mut Store, session: &SessionId, whole: &[WholeTranslation]) -> usize {
    let mut waiting = whole.iter().map(|it| (session.clone(), it.clone()));
    let mut waiting = waiting.by_ref().collect();
    store.keep_translations(&mut waiting).unwrap();
    waiting.len()
}

fn say(store: &mut Store, session: &SessionId, id: u64, frames: std::ops::Range<u64>, text: &str) {
    let spoken = [words(
        SYSTEM,
        frames.end,
        &[segment(id, SYSTEM, frames, text)],
    )];
    store.commit_transcript(session, &spoken).unwrap();
}

fn finish(store: &mut Store, session: &SessionId, frames: u64) {
    let cutoffs = [(MIC, frames), (SYSTEM, frames)];
    store.finalize(session, &end(&cutoffs), false).unwrap();
}

fn newest(store: &Store) -> NoteId {
    store.notes().unwrap()[0].id
}

/// Every sentence of the newest note, with its Vietnamese after a slash.
fn sentences(store: &Store) -> Vec<String> {
    let note = store.note(&newest(store)).unwrap();
    let show = |it: &Sentence| match &it.vietnamese {
        Some(vietnamese) => format!("{} / {}", it.english.as_str(), vietnamese.as_str()),
        None => it.english.as_str().to_owned(),
    };
    note.sentences.iter().flatten().map(show).collect()
}

/// A finished meeting of both sources with audio, words and Vietnamese.
fn meeting(store: &mut Store, title: &str) -> NoteId {
    let start = Origin::Start { title };
    let session = store.create_attempt(start, &BOTH, T0).unwrap().session;
    store.begin_recording(&session, &OPENED, true, T0).unwrap();
    for source in [MIC, SYSTEM] {
        hear(store, &session, source, 0, 100).unwrap();
    }
    say(store, &session, 1, 0..100, ENGLISH);
    assert_eq!(
        give(store, &session, &[whole(&[(1, 0, ENGLISH)], VIETNAMESE)]),
        0
    );
    finish(store, &session, 100);
    newest(store)
}

// ---- Vietnamese ----

#[test]
fn vietnamese_waits_for_the_final_words_and_stands_only_under_them() {
    let (_profile, mut store, session) = transcribing(KeepAudio::Off);
    let given = [
        whole(&[(1, 0, "We ship it, now.")], "Giao ngay."),
        whole(&[(1, 4, "It costs us fifteen.")], "Giá mười lăm."),
        whole(&[(1, 8, "Are there any questions?")], "Hỏi gì không?"),
    ];
    let mut waiting: Vec<_> = given
        .iter()
        .map(|it| (session.clone(), it.clone()))
        .collect();
    assert!(!store.keep_translations(&mut waiting).unwrap());
    assert_eq!(waiting.len(), 3, "the segment is still open");
    // The final text has another number, and other signs.
    let text = "We ship it now. It costs us fifty. Are there any questions? No.";
    say(&mut store, &session, 1, 0..50, text);
    assert!(store.keep_translations(&mut waiting).unwrap());
    assert!(waiting.is_empty(), "the wrong one is gone for good");
    let expected = [
        "We ship it now. / Giao ngay.",
        "It costs us fifty.",
        "Are there any questions? / Hỏi gì không?",
        "No.",
    ];
    assert_eq!(sentences(&store), expected);
    // The one for the right words, also after the end.
    finish(&mut store, &session, 100);
    let right = whole(&[(1, 4, "It costs us fifty.")], "Giá năm mươi.");
    assert_eq!(give(&mut store, &session, &[right]), 0);
    assert_eq!(sentences(&store)[1], "It costs us fifty. / Giá năm mươi.");
}

#[test]
fn a_joined_sentence_takes_the_place_of_its_first_part() {
    let (_profile, mut store, session) = transcribing(KeepAudio::Off);
    let (first, rest) = ("We need one more person.", "Who knows both systems.");
    say(
        &mut store,
        &session,
        1,
        0..20,
        &format!("Good. Hello to everyone. {first}"),
    );
    give(
        &mut store,
        &session,
        &[whole(&[(1, 4, first)], "Cần người.")],
    );
    assert_eq!(sentences(&store)[1], format!("{first} / Cần người."));
    let both = whole(&[(1, 4, first), (3, 0, rest)], "Cần người biết cả hai.");
    assert_eq!(give(&mut store, &session, std::slice::from_ref(&both)), 1);
    // The user spoke at the same time.
    let mine = segment(2, MIC, 20..30, "Yes, of course.");
    store
        .commit_transcript(&session, &[words(MIC, 30, &[mine])])
        .unwrap();
    say(
        &mut store,
        &session,
        3,
        25..60,
        &format!("{rest} They are rare."),
    );
    assert_eq!(give(&mut store, &session, &[both]), 0);
    let expected = [
        "Good. Hello to everyone.",
        "We need one more person who knows both systems. / Cần người biết cả hai.",
        "Yes, of course.",
        "They are rare.",
    ];
    assert_eq!(sentences(&store), expected);
    let note = store.note(&newest(&store)).unwrap();
    let places = &note.sentences[0][1].places;
    let texts = places.iter().map(|place| {
        let mut segments = note.transcripts[0].segments.iter();
        let segment = segments.find(|it| it.id == place.segment).unwrap();
        &segment.text.as_str()[place.range.clone()]
    });
    assert_eq!(texts.collect::<Vec<_>>(), [first, rest]);

    // The final text went on after the first part, so both are not one sentence.
    say(
        &mut store,
        &session,
        4,
        60..70,
        "I asked them twice. Then I left.",
    );
    say(&mut store, &session, 5, 70..80, "to help us out.");
    let wrong = whole(
        &[(4, 0, "I asked them twice."), (5, 0, "to help us out.")],
        "Sai.",
    );
    assert_eq!(give(&mut store, &session, &[wrong]), 0);
    assert!(sentences(&store).iter().all(|it| !it.contains("Sai")));
}

#[test]
fn vietnamese_of_words_that_never_came_does_not_wait_forever() {
    let (_profile, mut store, session) = transcribing(KeepAudio::Off);
    let lost = [whole(&[(7, 0, "Nobody stored it.")], "Mất.")];
    assert_eq!(give(&mut store, &session, &lost), 1);
    finish(&mut store, &session, 100);
    assert_eq!(give(&mut store, &session, &lost), 0);
    let note = newest(&store);
    store.delete_note(&note).unwrap();
    assert_eq!(give(&mut store, &session, &lost), 0);
}

// ---- Deleting ----

const OTHER: &str = "the other meeting";

/// Whether the deleted note is still there. Checks that both are whole, or that it left no trace.
fn is_there(profile: &Path) -> bool {
    let mut store = Store::open(profile).unwrap();
    let recovery = store.take_recovery();
    assert_eq!(recovery, Recovery::default(), "nothing to report");
    let notes = store.notes().unwrap();
    assert!(notes.iter().any(|note| note.title.as_str() == OTHER));
    for note in &notes {
        let found = store.note(&note.id).unwrap();
        assert_eq!(found.sentences[0][0].english.as_str(), ENGLISH);
        let vietnamese = found.sentences[0][0].vietnamese.as_ref();
        assert_eq!(vietnamese.unwrap().as_str(), VIETNAMESE);
        assert_eq!(note.sessions[0].audio, crate::notes::KeptAudio::Kept);
    }
    drop(store);
    let files = fs::read_dir(profile.join(MEDIA_DIR)).unwrap().count();
    assert_eq!(files, notes.len() * 2);
    for table in ["sessions", "segments", "translations"] {
        let count = text(profile, &format!("SELECT count(*) || '' FROM {table}"));
        assert_eq!(count, notes.len().to_string(), "{table}");
    }
    assert_eq!(text(profile, "SELECT max(file) FROM removed_audio"), "");
    // The backup has the words of both, so it goes with the first note that is deleted.
    let backup = profile.join(BACKUP);
    assert_eq!(backup.exists(), notes.len() == 2);
    notes.len() == 2
}

fn two_meetings(profile: &Path) -> NoteId {
    let mut store = Store::open(profile).unwrap();
    store.set_keep_audio(KeepAudio::UntilDeleted).unwrap();
    meeting(&mut store, OTHER);
    let note = meeting(&mut store, "the one to delete");
    drop(store);
    back_up(profile, BACKUP, 5);
    note
}

const BACKUP: &str = "turnlilt.sqlite3.v5-backup";

/// Leaves a copy of the store, as an update from this version does.
fn back_up(profile: &Path, name: &str, version: i64) {
    let path = profile.join(name);
    fs::copy(profile.join(DATABASE_FILE), &path).unwrap();
    let copy = Connection::open(path).unwrap();
    copy.pragma_update(None, "user_version", version).unwrap();
}

/// Does nothing on its own. The next test runs it in a process of its own, which dies at a step.
#[test]
fn deleting_child() {
    let Some(root) = std::env::var_os(CHILD_ROOT) else {
        return;
    };
    let mut store = Store::open(&PathBuf::from(root)).unwrap();
    let note = newest(&store);
    let at = std::env::var(CHILD_STEP).unwrap().parse().unwrap();
    PLAN.set(Some((at, Mode::Die)));
    store.delete_note(&note).unwrap();
}

#[test]
fn a_crash_at_every_step_of_deleting_leaves_a_whole_note_or_none() {
    let mut there = Vec::new();
    for step in 0.. {
        let profile = TempDir::new().unwrap();
        two_meetings(profile.path());
        let name = "store::sessions_tests::library::deleting_child";
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name])
            .envs([
                (CHILD_ROOT, profile.path().as_os_str()),
                (CHILD_STEP, step.to_string().as_ref()),
            ])
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&child.stdout);
        assert!(!log.contains("panicked"), "step {step}: {log}");
        there.push(is_there(profile.path()));
        if child.status.success() {
            break;
        }
    }
    // Before the rows are gone, and while the files go.
    assert!(there.iter().filter(|there| **there).count() >= 3);
    assert!(there.iter().filter(|there| !**there).count() >= 6);
    assert!(there.is_sorted_by(|a, b| a >= b), "{there:?}");
}

#[test]
fn a_failure_at_every_step_of_deleting_can_be_repeated() {
    for step in 0.. {
        let profile = TempDir::new().unwrap();
        let note = two_meetings(profile.path());
        let mut store = Store::open(profile.path()).unwrap();
        PLAN.set(Some((step, Mode::Fail)));
        let deleted = store.delete_note(&note);
        let has_failed = PLAN.take().is_none();
        if deleted.is_err() {
            assert_eq!(store.notes().unwrap().len(), 2);
            store.delete_note(&note).unwrap();
        } else {
            // The files are tried again.
            store.expire_media(T0).unwrap();
        }
        drop(store);
        assert!(!is_there(profile.path()));
        if !has_failed {
            break;
        }
    }
}

#[test]
fn audio_of_a_deleted_note_that_cannot_go_is_reported_and_tried_again() {
    let profile = TempDir::new().unwrap();
    let note = two_meetings(profile.path());
    let mut store = Store::open(profile.path()).unwrap();
    let query = "SELECT file FROM media ORDER BY rowid DESC LIMIT 1";
    let file: String = store.conn.query_row(query, [], |row| row.get(0)).unwrap();
    // Nothing deletes a folder with that name.
    let obstacle = profile.path().join(MEDIA_DIR).join(&file);
    fs::remove_file(&obstacle).unwrap();
    fs::create_dir(&obstacle).unwrap();
    store.delete_note(&note).unwrap();
    assert_eq!(store.notes().unwrap().len(), 1);
    assert_eq!(store.expire_media(T0).unwrap().failed.concat(), file);
    drop(store);
    let recovery = Store::open(profile.path()).unwrap().take_recovery();
    assert_eq!(recovery.media_problems, [file]);
    assert_eq!(recovery.unlisted, [], "it is not a lost recording");
    fs::remove_dir(&obstacle).unwrap();
    assert!(!is_there(profile.path()));
}

#[test]
fn the_words_of_a_deleted_note_are_not_left_in_the_files() {
    let profile = TempDir::new().unwrap();
    let mut store = Store::open(profile.path()).unwrap();
    let note = meeting(&mut store, "Zebra plans");
    let holds = |word: &str| {
        let files = fs::read_dir(profile.path()).unwrap();
        let paths = files.map(|file| file.unwrap().path());
        let mut contents = paths.filter(|it| it.is_file()).map(fs::read);
        contents.any(|it| {
            it.unwrap()
                .windows(word.len())
                .any(|it| it == word.as_bytes())
        })
    };
    for word in ["zebra", "Zebra plans", "ngựa vằn"] {
        assert!(holds(word), "{word}");
    }
    store.delete_note(&note).unwrap();
    for word in ["zebra", "Zebra plans", "ngựa vằn"] {
        assert!(!holds(word), "{word}");
    }
}

/// The marks of deleted words that are still in a file of the profile, also inside of its folders.
fn marks_left(dir: &Path, mark: &str) -> Vec<String> {
    let mut left = Vec::new();
    for file in fs::read_dir(dir).unwrap() {
        let path = file.unwrap().path();
        if path.is_dir() {
            left.extend(marks_left(&path, mark));
            continue;
        }
        let bytes = fs::read(&path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let count = bytes
            .windows(mark.len())
            .filter(|it| *it == mark.as_bytes())
            .count();
        if count > 0 {
            left.push(format!("{name}: {count}"));
        }
    }
    left
}

/// Writes long meetings into an open store file, each word group with the mark of its meeting.
fn fill(conn: &Connection, has_vietnamese: bool) {
    let space: String = conn
        .query_row("SELECT id FROM spaces", [], |row| row.get(0))
        .unwrap();
    for meeting in 1..=4 {
        let id = format!("{:032x}", 0xabc0 + meeting);
        let add = |sql: &str, values: &[&dyn rusqlite::ToSql]| {
            conn.execute(sql, values).unwrap();
        };
        let title = format!("title-mark{meeting}-");
        add(
            "INSERT INTO notes (id, space_id, title, created_at) VALUES (?1, ?2, ?3, ?4)",
            &[&id, &space, &title, &(5000 + meeting)],
        );
        add(
            "INSERT INTO sessions VALUES (?1, ?1, 1, 'start', 'saved', 'off', 1, 2, 'stopped')",
            &[&id],
        );
        add(
            "INSERT INTO session_inputs VALUES
                 (?1, 'system', NULL, 48000, 90000, 90000, 'stopped', 90000)",
            &[&id],
        );
        for segment in 1..=300_i64 {
            // Lengths from a word to more than a page.
            let text = format!("-mark{meeting}- word ").repeat((segment * 37 % 40 + 1) as usize);
            let text = if segment % 50 == 0 {
                text.repeat(12)
            } else {
                text
            };
            add(
                "INSERT INTO segments VALUES (?1, ?2, 'system', 1, ?3, ?4, 0, 1, ?5, 'en')",
                &[&id, &segment, &segment, &(segment + 1), &text],
            );
        }
        // Older sentences can get theirs later.
        for number in (1..=300_i64).filter(|_| has_vietnamese) {
            let text = format!("-mark{meeting}- từ ").repeat((number % 20 + 1) as usize);
            add(
                "INSERT INTO translations VALUES (?1, ?2, 0, ?2, 5, ?3)",
                &[&id, &(number * 11 % 301), &text],
            );
        }
    }
}

#[test]
fn long_meetings_leave_no_word_in_unused_parts_of_the_store() {
    for is_old in [true, false] {
        let profile = if is_old {
            crate::store::tests::old_store(5)
        } else {
            let profile = TempDir::new().unwrap();
            drop(Store::open(profile.path()).unwrap());
            profile
        };
        if is_old {
            fill(
                &Connection::open(profile.path().join(DATABASE_FILE)).unwrap(),
                false,
            );
        } else {
            let store = Store::open(profile.path()).unwrap();
            fill(&store.conn, true);
        }
        let mut store = Store::open(profile.path()).unwrap();
        let note = NoteId(0xabc2_u128.to_be_bytes());
        assert!(!marks_left(profile.path(), "-mark2-").is_empty());
        store.delete_note(&note).unwrap();
        let left = marks_left(profile.path(), "-mark2-");
        assert!(left.is_empty(), "updated: {is_old}, {left:?}");
        assert!(!marks_left(profile.path(), "-mark3-").is_empty());
    }
}

#[test]
fn only_backups_of_the_store_go_and_only_with_a_deleted_note() {
    let profile = TempDir::new().unwrap();
    let note = two_meetings(profile.path());
    let path = |name: &str| profile.path().join(format!("{DATABASE_FILE}{name}"));
    let ours = [
        (".v5-backup", 5),
        (".v5-backup-2", 5),
        (".v1-backup-13", 1),
        (".v4-backup.partial", 4),
    ];
    for (name, version) in ours {
        back_up(profile.path(), &format!("{DATABASE_FILE}{name}"), version);
    }
    let beside = [
        ".v5-backup-journal",
        ".v5-backup-2-wal",
        ".v3-backup-shm",
        ".v4-backup.partial-journal",
    ];
    // Similar names, names that something else had first, and a backup of a later update.
    let foreign = [
        ".v5-backup copy",
        ".v5-backup-old",
        ".v5-backup-1",
        ".v05-backup",
        ".v0-backup",
        ".v5-backup.partial.txt",
        ".v2-backup",
        ".v2-backup-journal",
        ".backup",
        "x.v5-backup",
    ];
    for name in beside.iter().chain(&foreign) {
        fs::write(path(name), b"mine").unwrap();
    }
    fs::create_dir(path(".v3-backup-2")).unwrap();
    for (name, version) in [(".v6-backup", 6), (".v4-backup", 5)] {
        back_up(profile.path(), &format!("{DATABASE_FILE}{name}"), version);
    }
    let all_there = |names: &[&str]| names.iter().all(|name| path(name).exists());
    let ours = ours.map(|(name, _)| name);

    let mut store = Store::open(profile.path()).unwrap();
    let folder = store.create_folder("Payments").unwrap();
    store.move_note(&note, Some(folder)).unwrap();
    store.rename_note(&note, "Rollout").unwrap();
    store.delete_folder(folder).unwrap();
    store.expire_media(T0).unwrap();
    drop(store);
    let mut store = Store::open(profile.path()).unwrap();
    assert!(
        all_there(&ours) && all_there(&beside),
        "nothing was deleted"
    );

    store.delete_note(&note).unwrap();
    for name in ours.iter().chain(&beside) {
        assert!(!path(name).exists(), "{name}");
    }
    assert!(all_there(&foreign));
    assert!(all_there(&[".v3-backup-2", ".v6-backup", ".v4-backup"]));
    for name in foreign {
        assert_eq!(fs::read(path(name)).unwrap(), b"mine", "{name}");
    }
}

#[cfg(unix)]
#[test]
fn a_backup_that_cannot_go_keeps_neither_the_note_nor_the_next_launch() {
    use std::os::unix::fs::PermissionsExt;
    let profile = TempDir::new().unwrap();
    let note = two_meetings(profile.path());
    let backup = profile.path().join(BACKUP);
    let set = |mode| fs::set_permissions(&backup, fs::Permissions::from_mode(mode)).unwrap();
    // Nobody can tell whose it is.
    set(0o000);
    let mut store = Store::open(profile.path()).unwrap();
    store.delete_note(&note).unwrap();
    drop(store);
    let store = Store::open(profile.path()).unwrap();
    assert_eq!(store.notes().unwrap().len(), 1);
    drop(store);
    assert!(backup.exists());
    set(0o600);
    assert!(!is_there(profile.path()));
}

#[test]
fn a_note_that_records_or_saves_is_not_deleted() {
    let profile = TempDir::new().unwrap();
    let mut store = Store::open(profile.path()).unwrap();
    let note = meeting(&mut store, "Weekly");
    let refuses = |store: &mut Store, state: &str| {
        assert!(store.notes().unwrap()[0].is_in_use(), "{state}");
        let refused = code(store.delete_note(&note));
        assert_eq!(refused, ErrorCode::NoteInUse, "{state}");
        assert_eq!(sentences(store)[0], format!("{ENGLISH} / {VIETNAMESE}"));
    };
    // Recorded again, so an earlier session is finished.
    let id = sessions::NoteId::from(note);
    let resume = Origin::Resume { note: &id };
    let session = store.create_attempt(resume, &BOTH, T0).unwrap().session;
    refuses(&mut store, "prepares");
    store.begin_recording(&session, &OPENED, true, T0).unwrap();
    refuses(&mut store, "records");
    let cutoffs = [(MIC, 0), (SYSTEM, 0)];
    store.stop(&session, &end(&cutoffs)).unwrap();
    refuses(&mut store, "saves");
    store.finalize(&session, &end(&[]), false).unwrap();
    store.delete_note(&note).unwrap();
    assert_eq!(store.notes().unwrap(), []);
    assert_eq!(code(store.delete_note(&note)), ErrorCode::NotFound);
}

// ---- Folders and titles ----

#[test]
fn folders_hold_notes_and_give_them_back() {
    let profile = TempDir::new().unwrap();
    let mut store = Store::open(profile.path()).unwrap();
    let note = meeting(&mut store, "Weekly");
    let payments = store.create_folder("  Thanh Toán ").unwrap();
    let mobile = store.create_folder("Mobile").unwrap();
    let place = |store: &Store| store.notes().unwrap()[0].folder;
    assert_eq!(place(&store), None);
    store.move_note(&note, Some(payments)).unwrap();
    assert_eq!(place(&store), Some(payments));
    // A name is taken in any case, but not by the folder itself.
    for name in ["THANH TOÁN", "mobile"] {
        assert_eq!(code(store.create_folder(name)), ErrorCode::NameTaken);
    }
    let taken = store.rename_folder(mobile, "thanh toán");
    assert_eq!(code(taken), ErrorCode::NameTaken);
    store.rename_folder(payments, "THANH TOÁN").unwrap();
    let longest = "ổ".repeat(FOLDER_NAME);
    store.rename_folder(mobile, &longest).unwrap();
    for name in ["", " \n ", "a\nb", &format!("{longest}x")] {
        assert_eq!(code(store.create_folder(name)), ErrorCode::NameInvalid);
        let renamed = store.rename_folder(mobile, name);
        assert_eq!(code(renamed), ErrorCode::NameInvalid);
    }
    drop(store);
    let mut store = Store::open(profile.path()).unwrap();
    let folder = |id, name: &str| Folder {
        id,
        name: name.into(),
    };
    let expected = [folder(payments, "THANH TOÁN"), folder(mobile, &longest)];
    assert_eq!(store.folders().unwrap(), expected);
    assert_eq!(place(&store), Some(payments));

    store.delete_folder(payments).unwrap();
    assert_eq!(place(&store), None, "in No Folder");
    assert_eq!(sentences(&store).len(), 1);
    for gone in [payments, FolderId([7; 16])] {
        let results = [
            store.delete_folder(gone),
            store.rename_folder(gone, "New"),
            store.move_note(&note, Some(gone)),
        ];
        for result in results {
            assert_eq!(code(result), ErrorCode::NotFound);
        }
    }
    store.move_note(&note, Some(mobile)).unwrap();
    store.move_note(&note, None).unwrap();
    assert_eq!(place(&store), None);
}

#[test]
fn a_title_can_change_and_is_never_empty() {
    let profile = TempDir::new().unwrap();
    let mut store = Store::open(profile.path()).unwrap();
    let note = meeting(&mut store, "Weekly");
    store.rename_note(&note, " Họp tuần ").unwrap();
    for title in [" ", "a\rb", &"x".repeat(NOTE_TITLE + 1)] {
        let renamed = store.rename_note(&note, title);
        assert_eq!(code(renamed), ErrorCode::NameInvalid);
    }
    assert_eq!(store.notes().unwrap()[0].title.as_str(), "Họp tuần");
    let gone = store.rename_note(&NoteId([7; 16]), "New");
    assert_eq!(code(gone), ErrorCode::NotFound);
}
