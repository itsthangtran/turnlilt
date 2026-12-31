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
    notes.len() == 2
}

fn two_meetings(profile: &Path) -> NoteId {
    let mut store = Store::open(profile).unwrap();
    store.set_keep_audio(KeepAudio::UntilDeleted).unwrap();
    meeting(&mut store, OTHER);
    meeting(&mut store, "the one to delete")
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
    assert!(there.iter().filter(|there| !**there).count() >= 4);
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
