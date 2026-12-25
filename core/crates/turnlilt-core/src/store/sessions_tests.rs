use std::cell::Cell;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::Command;

use tempfile::TempDir;

use super::sessions::*;
use super::*;
use crate::media::MEDIA_DIR;

const T0: UnixMillis = 1_700_000_000_000;
const DAY: i64 = 24 * 60 * 60 * 1000;
const MS: i64 = 1_000_000;
const RATE: u32 = 48_000;
const HEADER: usize = 68;

#[derive(Clone, Copy)]
enum Mode {
    Die,
    Fail,
}

thread_local! {
    /// How many more steps this thread takes before the planned one, and what happens there.
    static PLAN: Cell<Option<(u32, Mode)>> = const { Cell::new(None) };
}

pub(super) fn step(conn: &Connection) -> io::Result<()> {
    let Some((left, mode)) = PLAN.get() else {
        return Ok(());
    };
    if left > 0 {
        PLAN.set(Some((left - 1, mode)));
        return Ok(());
    }
    PLAN.set(None);
    match mode {
        Mode::Fail => Err(io::Error::other("planned")),
        Mode::Die => {
            // Puts the changed pages in the store file, so that only the journal can undo them.
            conn.cache_flush().unwrap();
            std::process::abort();
        }
    }
}

/// A value that identifies the source and the frame.
fn value(source: Source, frame: u64) -> i16 {
    let sign = if source == Source::Mic { 1 } else { -1 };
    sign * (i16::try_from(frame % 30_000).unwrap() + 1)
}

fn samples(source: Source, frames: impl Iterator<Item = u64>) -> Vec<f32> {
    frames
        .map(|frame| f32::from(value(source, frame)) / f32::from(i16::MAX))
        .collect()
}

fn part(source: Source, frame: u64, ms: i64, samples: &[f32]) -> Progress<'_> {
    Progress {
        source,
        frame,
        session_ns: ms * MS,
        overflows: &[],
        samples,
    }
}

fn end(cutoffs: &[(Source, u64)]) -> CaptureEnd<'_> {
    CaptureEnd {
        at: T0 + 40,
        reason: EndReason::Stopped,
        cutoffs,
    }
}

/// The first column of the only row. Empty for NULL.
fn text(profile: &Path, query: &str) -> String {
    Connection::open(profile.join(DATABASE_FILE))
        .unwrap()
        .query_row(query, [], |row| row.get::<_, Option<String>>(0))
        .unwrap()
        .unwrap_or_default()
}

/// Committed offset of a source of the only session.
fn committed(profile: &Path, source: &str) -> u64 {
    let query = format!(
        "SELECT CAST(coalesce(max(committed), 0) AS TEXT) FROM session_inputs
         WHERE source = '{source}'"
    );
    text(profile, &query).parse().unwrap()
}

fn media_states(profile: &Path) -> String {
    text(
        profile,
        "SELECT group_concat(state) FROM (SELECT state FROM media ORDER BY rowid)",
    )
}

fn code<T>(result: Result<T, CoreError>) -> ErrorCode {
    result.err().expect("the call must fail").code()
}

const BOTH: [(Source, Option<&str>); 2] = [(Source::Mic, Some("made-up")), (Source::System, None)];
const OPENED: [(Source, u32); 2] = [(Source::Mic, RATE), (Source::System, RATE)];

/// A store with a session that records both sources.
fn recording(keep_audio: KeepAudio) -> (TempDir, Store, SessionId) {
    let profile = TempDir::new().unwrap();
    let mut store = Store::open(profile.path()).unwrap();
    store.set_keep_audio(keep_audio).unwrap();
    let session = begin(&mut store);
    (profile, store, session)
}

fn begin(store: &mut Store) -> SessionId {
    let session = store
        .create_attempt(Origin::Start { title: "Note" }, &BOTH, T0)
        .unwrap()
        .session;
    store.begin_recording(&session, &OPENED, T0).unwrap();
    session
}

/// Commits the first `frame` frames of both sources.
fn commit_both(store: &mut Store, session: &SessionId, frame: u64) {
    let mic = samples(Source::Mic, 0..frame);
    let system = samples(Source::System, 0..frame);
    let parts = [
        part(Source::Mic, frame, 10, &mic),
        part(Source::System, frame, 10, &system),
    ];
    store.commit_progress(session, &parts).unwrap();
}

// ---- One meeting, interrupted everywhere ----

const OPERATIONS: usize = 11;

/// Operation number `index` of one meeting that uses every write. System ends early, frames 150
/// to 180 of the microphone are lost and its last commit lands after Stop.
fn operation(
    store: &mut Store,
    session: &mut Option<SessionId>,
    index: usize,
) -> Result<(), CoreError> {
    if index == 0 {
        return store.set_keep_audio(KeepAudio::Days7).map(drop);
    }
    if index == 1 {
        let attempt = store.create_attempt(Origin::Start { title: "Note" }, &BOTH, T0)?;
        *session = Some(attempt.session);
        return Ok(());
    }
    let session = session.as_ref().unwrap();
    let mic = |frames| samples(Source::Mic, frames);
    let system = |frames| samples(Source::System, frames);
    match index {
        2 => store.begin_recording(session, &OPENED, T0),
        3 => store.commit_progress(
            session,
            &[
                part(Source::Mic, 100, 10, &mic(0..100)),
                part(Source::System, 100, 10, &system(0..100)),
            ],
        ),
        4 => {
            let samples = samples(Source::Mic, (100..150).chain(180..250));
            let lost = [Overflow {
                start_frame: 150,
                end_frame: 180,
                start_ns: 15 * MS,
                end_ns: 18 * MS,
            }];
            let part = Progress {
                overflows: &lost,
                ..part(Source::Mic, 250, 25, &samples)
            };
            store.commit_progress(session, &[part])
        }
        5 => store.end_input(session, Source::System, 150, 15 * MS),
        6 => store.commit_progress(session, &[part(Source::System, 150, 15, &system(100..150))]),
        7 => store.stop(session, &end(&[(Source::Mic, 300)])),
        8 => store.commit_progress(session, &[part(Source::Mic, 300, 30, &mic(250..300))]),
        9 => {
            let (finished, problems) = store.finalize(session, &end(&[]), false)?;
            assert_eq!(finished.outcome, Outcome::Saved);
            assert_eq!(finished.saved_ns, 30 * MS);
            assert!(problems.is_empty());
            Ok(())
        }
        10 => {
            let expiry = store.expire_media(T0 + 40 + 7 * DAY)?;
            assert_eq!((expiry.deleted, expiry.failed.len()), (2, 0));
            Ok(())
        }
        _ => unreachable!(),
    }
}

/// Committed frames of microphone and system once `done` operations have returned.
fn committed_after(done: usize) -> (u64, u64) {
    match done {
        0..=3 => (0, 0),
        4 => (100, 100),
        5..=6 => (250, 100),
        7..=8 => (250, 150),
        _ => (300, 150),
    }
}

/// The exact samples that a file must hold for a committed offset.
fn kept(source: Source, frame: u64) -> Vec<u8> {
    (0..frame)
        .filter(|frame| source == Source::System || !(150..180).contains(frame))
        .flat_map(|frame| value(source, frame).to_le_bytes())
        .collect()
}

/// Every file that the store calls retained holds at least the committed audio. With `exact`,
/// it holds nothing else, and no other file is left.
fn assert_audio(profile: &Path, exact: bool) {
    let dir = profile.join(MEDIA_DIR);
    let mut names = Vec::new();
    for (source, name) in [(Source::Mic, "mic"), (Source::System, "system")] {
        let query =
            format!("SELECT max(file) FROM media WHERE source = '{name}' AND state = 'retained'");
        let file = text(profile, &query);
        if file.is_empty() {
            continue;
        }
        let expected = kept(source, committed(profile, name));
        if !exact && expected.is_empty() {
            // Recovery removes a file without audio before the row.
            continue;
        }
        let bytes = fs::read(dir.join(&file)).unwrap();
        let audio = &bytes[HEADER..];
        assert!(audio.starts_with(&expected), "{file} lacks committed audio");
        if exact {
            assert_eq!(audio.len(), expected.len(), "{file} holds more");
        }
        names.push(file);
    }
    if exact && let Ok(files) = fs::read_dir(dir) {
        let mut found: Vec<_> = files
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        found.sort();
        names.sort();
        assert_eq!(found, names, "files without a row, or the reverse");
    }
}

const CHILD_ROOT: &str = "TURNLILT_TEST_MEETING_ROOT";
const CHILD_STEP: &str = "TURNLILT_TEST_MEETING_STEP";
const CHILD_TASK: &str = "TURNLILT_TEST_MEETING_TASK";

/// Does nothing on its own. The next tests run it in a process of its own, which dies at a step.
#[test]
fn meeting_child() {
    let Some(root) = std::env::var_os(CHILD_ROOT) else {
        return;
    };
    let root = PathBuf::from(root);
    let at = std::env::var(CHILD_STEP).unwrap().parse().unwrap();
    PLAN.set(Some((at, Mode::Die)));
    let mut store = Store::open(&root.join("profile")).unwrap();
    if std::env::var(CHILD_TASK).unwrap() == "open" {
        return;
    }
    let mut done = fs::File::create(root.join("done")).unwrap();
    let mut session = None;
    for index in 0..OPERATIONS {
        operation(&mut store, &mut session, index).unwrap();
        done.write_all(b".").unwrap();
    }
}

/// Runs the task `open` or `meet`. False once the child finishes without reaching the step.
fn child_dies(root: &TempDir, step: u32, task: &str) -> bool {
    let step = step.to_string();
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "store::sessions_tests::meeting_child"])
        .envs([
            (CHILD_ROOT, root.path().as_os_str()),
            (CHILD_STEP, step.as_ref()),
            (CHILD_TASK, task.as_ref()),
        ])
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&output.stdout);
    assert!(!log.contains("panicked"), "step {step}: {log}");
    !output.status.success()
}

/// Opens after a crash that followed `done` operations, and checks what is left.
fn assert_recovers(profile: &Path, done: usize) {
    // While due files are being deleted, a file may be gone before its row says so.
    if done < 10 {
        assert_audio(profile, false);
    }
    let recovery = Store::open(profile).unwrap().take_recovery();
    assert_eq!(recovery.media_problems, Vec::<String>::new(), "{done}");
    let outcomes: Vec<_> = recovery
        .sessions
        .iter()
        .map(|session| (session.outcome, session.saved_ns))
        .collect();
    let expected = match done {
        0..=2 | 10.. => vec![],
        3 => vec![(Outcome::Failed, 0)],
        // Neither source is complete, so the earlier end counts.
        4..=6 => vec![(Outcome::Recoverable, 10 * MS)],
        7..=8 => vec![(Outcome::Recoverable, 25 * MS)],
        9 => vec![(Outcome::Recoverable, 30 * MS)],
    };
    assert_eq!(outcomes, expected, "after {done} operations");
    assert_eq!(
        (committed(profile, "mic"), committed(profile, "system")),
        committed_after(done),
        "after {done} operations"
    );
    assert_audio(profile, true);
    let rows = text(
        profile,
        "SELECT (SELECT count(*) FROM sessions) || ' ' || (SELECT count(*) FROM notes)",
    );
    assert_eq!(rows, if done < 3 { "0 0" } else { "1 1" });
    let again = Store::open(profile).unwrap().take_recovery();
    assert_eq!(again, Recovery::default(), "only once");
}

#[test]
fn a_crash_at_every_step_leaves_the_committed_prefix() {
    let mut seen = [false; OPERATIONS];
    for step in 0.. {
        let root = TempDir::new().unwrap();
        if !child_dies(&root, step, "meet") {
            assert_eq!(
                fs::read(root.path().join("done")).unwrap().len(),
                OPERATIONS
            );
            break;
        }
        // The first steps belong to opening an empty profile.
        if let Ok(done) = fs::read(root.path().join("done")) {
            seen[done.len()] = true;
            assert_recovers(&root.path().join("profile"), done.len());
        }
    }
    // The first operation is a preference, which has no step.
    assert!(seen[1..].iter().all(|seen| *seen), "{seen:?}");
}

#[test]
fn a_crash_at_every_step_of_recovery_loses_nothing() {
    for done in [2, 3, 5, 8, 9] {
        let mut deaths = 0;
        loop {
            let root = TempDir::new().unwrap();
            let profile = root.path().join("profile");
            let mut store = Store::open(&profile).unwrap();
            let mut session = None;
            for index in 0..done {
                operation(&mut store, &mut session, index).unwrap();
            }
            drop(store);
            // Audio that was written but not committed, cut off within a sample.
            for file in fs::read_dir(profile.join(MEDIA_DIR)).into_iter().flatten() {
                fs::OpenOptions::new()
                    .append(true)
                    .open(file.unwrap().path())
                    .unwrap()
                    .write_all(&[7; 501])
                    .unwrap();
            }
            if !child_dies(&root, deaths, "open") {
                // It recovered in full, so nothing is left to repair.
                let again = Store::open(&profile).unwrap().take_recovery();
                assert_eq!(again, Recovery::default());
                assert_audio(&profile, true);
                break;
            }
            deaths += 1;
            assert_recovers(&profile, done);
        }
        assert!(deaths >= 2, "recovery after {done} has steps");
    }
}

#[test]
fn a_failure_at_every_step_changes_nothing_and_can_be_repeated() {
    let mut failures = 0;
    loop {
        let profile = TempDir::new().unwrap();
        let mut store = Store::open(profile.path()).unwrap();
        let mut session = None;
        let mut failed = false;
        PLAN.set(Some((failures, Mode::Fail)));
        for index in 0..OPERATIONS {
            if let Err(error) = operation(&mut store, &mut session, index) {
                assert_eq!(error.code(), ErrorCode::StoreWriteFailed);
                assert!(!failed, "only one step fails");
                failed = true;
                operation(&mut store, &mut session, index).unwrap();
            }
            if index == 9 {
                // The open store holds the lock. Reading it takes no planned step.
                let plan = PLAN.take();
                drop(store);
                assert_audio(profile.path(), true);
                store = Store::open(profile.path()).unwrap();
                PLAN.set(plan);
            }
        }
        PLAN.set(None);
        drop(store);
        assert_eq!(committed(profile.path(), "mic"), 300);
        assert_eq!(committed(profile.path(), "system"), 150);
        assert_audio(profile.path(), true);
        assert_eq!(media_states(profile.path()), "deleted,deleted");
        if !failed {
            break;
        }
        failures += 1;
    }
    assert!(failures > 20, "{failures}");
}

#[test]
fn a_full_disk_keeps_the_committed_prefix() {
    let (profile, mut store, session) = recording(KeepAudio::Days7);
    commit_both(&mut store, &session, 100);
    let pages: i64 = store
        .conn
        .pragma_query_value(None, "page_count", |row| row.get(0))
        .unwrap();
    store
        .conn
        .query_row(&format!("PRAGMA max_page_count = {pages}"), [], |_| Ok(()))
        .unwrap();
    let mut frame = 100;
    let error = loop {
        let mic = samples(Source::Mic, std::iter::once(frame));
        let part = part(Source::Mic, frame + 1, frame as i64, &mic);
        match store.commit_progress(&session, &[part]) {
            Ok(()) => frame += 1,
            Err(error) => break error,
        }
    };
    assert_eq!(error.code(), ErrorCode::StoreWriteFailed);
    drop(store);
    assert_eq!(committed(profile.path(), "mic"), frame);
    let recovery = Store::open(profile.path()).unwrap().take_recovery();
    assert_eq!(recovery.sessions[0].outcome, Outcome::Recoverable);
    let file = format!("{}-mic.caf", session.0);
    let file = fs::metadata(profile.path().join(MEDIA_DIR).join(file)).unwrap();
    assert_eq!(file.len(), HEADER as u64 + frame * 2);
}

#[test]
fn audio_that_cannot_be_written_is_not_committed() {
    let (profile, mut store, session) = recording(KeepAudio::Days7);
    commit_both(&mut store, &session, 100);
    store.media.close(&format!("{}-mic.caf", session.0));
    let system = samples(Source::System, 100..110);
    let mic = samples(Source::Mic, 100..110);
    let parts = [
        part(Source::System, 110, 11, &system),
        part(Source::Mic, 110, 11, &mic),
    ];
    let failed = store.commit_progress(&session, &parts);
    assert_eq!(code(failed), ErrorCode::StoreWriteFailed);
    drop(store);
    // Neither source, because one commit covers both.
    assert_eq!(committed(profile.path(), "mic"), 100);
    assert_eq!(committed(profile.path(), "system"), 100);
}

// ---- Keep Audio ----

#[test]
fn without_keep_audio_nothing_is_ever_written_beside_the_store() {
    let profile = TempDir::new().unwrap();
    let mut store = Store::open(profile.path()).unwrap();
    let only_the_store = || {
        for file in fs::read_dir(profile.path()).unwrap() {
            let name = file.unwrap().file_name().into_string().unwrap();
            assert!(name.starts_with(DATABASE_FILE), "{name}");
        }
    };
    let mut session = None;
    for index in 1..OPERATIONS - 1 {
        operation(&mut store, &mut session, index).unwrap();
        only_the_store();
    }
    assert_eq!(store.expire_media(i64::MAX).unwrap(), Expiry::default());
    let abandoned = begin(&mut store);
    commit_both(&mut store, &abandoned, 10);
    drop(store);
    let recovery = Store::open(profile.path()).unwrap().take_recovery();
    assert_eq!(recovery.sessions[0].outcome, Outcome::Recoverable);
    only_the_store();
}

#[test]
fn the_setting_is_pinned_at_start_and_never_changes_earlier_sessions() {
    let profile = TempDir::new().unwrap();
    let mut store = Store::open(profile.path()).unwrap();
    let mut sessions = Vec::new();
    for (setting, days) in [
        (KeepAudio::Days7, Some(7)),
        (KeepAudio::Days30, Some(30)),
        (KeepAudio::Days90, Some(90)),
        (KeepAudio::UntilDeleted, None),
    ] {
        let (preferences, changed) = store.set_keep_audio(setting).unwrap();
        assert!(changed && preferences.keep_audio == setting);
        assert!(!store.set_keep_audio(setting).unwrap().1);
        let start = Origin::Start { title: "" };
        let attempt = store.create_attempt(start, &BOTH[..1], T0).unwrap();
        assert_eq!(attempt.keep_audio, setting);
        store.set_keep_audio(KeepAudio::Off).unwrap();
        let session = attempt.session;
        store.begin_recording(&session, &OPENED[..1], T0).unwrap();
        let mic = samples(Source::Mic, 0..10);
        store
            .commit_progress(&session, &[part(Source::Mic, 10, 1, &mic)])
            .unwrap();
        store
            .finalize(&session, &end(&[(Source::Mic, 10)]), false)
            .unwrap();
        // Counted from the end of the capture.
        sessions.push((session, days.map(|days| T0 + 40 + days * DAY)));
    }
    // One millisecond before each due time nothing goes, and then exactly that one.
    for due in 0..3 {
        let expires = sessions[due].1.unwrap();
        assert_eq!(store.expire_media(expires - 1).unwrap().deleted, 0);
        assert_eq!(store.expire_media(expires).unwrap().deleted, 1);
        for (index, (session, _)) in sessions.iter().enumerate() {
            let file = format!("{}-mic.caf", session.0);
            let file = profile.path().join(MEDIA_DIR).join(file);
            assert_eq!(file.exists(), index > due, "{index} at {due}");
        }
    }
    assert_eq!(store.expire_media(i64::MAX).unwrap().deleted, 0);
    drop(store);
    assert_eq!(
        media_states(profile.path()),
        "deleted,deleted,deleted,retained"
    );
}

#[test]
fn a_failed_deletion_is_reported_and_tried_again() {
    let (profile, mut store, session) = recording(KeepAudio::Days7);
    commit_both(&mut store, &session, 10);
    let cutoffs = [(Source::Mic, 10), (Source::System, 10)];
    store.finalize(&session, &end(&cutoffs), false).unwrap();
    let file = format!("{}-mic.caf", session.0);
    let path = profile.path().join(MEDIA_DIR).join(&file);
    // A directory cannot be removed as a file on any OS.
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    let due = T0 + 40 + 7 * DAY;
    let expiry = store.expire_media(due).unwrap();
    assert_eq!((expiry.deleted, expiry.failed), (1, vec![file]));
    drop(store);
    assert_eq!(media_states(profile.path()), "retained,deleted");

    // Also after a restart, which finds something that is not the recording.
    let mut store = Store::open(profile.path()).unwrap();
    assert_eq!(store.expire_media(due).unwrap().failed.len(), 1);
    fs::remove_dir(&path).unwrap();
    assert_eq!(store.expire_media(due).unwrap().deleted, 1);
    drop(store);
    assert_eq!(media_states(profile.path()), "deleted,deleted");
}

#[test]
fn opening_makes_files_and_rows_agree() {
    let (profile, mut store, session) = recording(KeepAudio::UntilDeleted);
    commit_both(&mut store, &session, 10);
    let cutoffs = [(Source::Mic, 10), (Source::System, 10)];
    store.finalize(&session, &end(&cutoffs), false).unwrap();
    drop(store);
    let dir = profile.path().join(MEDIA_DIR);
    let mic = dir.join(format!("{}-mic.caf", session.0));
    let system = dir.join(format!("{}-system.caf", session.0));
    let stray = dir.join(format!("{}-mic.caf", "0".repeat(32)));
    let other = dir.join("holiday.caf");
    for path in [&stray, &other] {
        fs::write(path, b"x").unwrap();
    }
    // Longer than committed and not writable for now.
    fs::OpenOptions::new()
        .append(true)
        .open(&mic)
        .unwrap()
        .write_all(&[1; 5])
        .unwrap();
    let writable = fs::metadata(&mic).unwrap().permissions();
    let mut locked = writable.clone();
    locked.set_readonly(true);
    fs::set_permissions(&mic, locked).unwrap();
    // Shorter than committed.
    let file = fs::OpenOptions::new().write(true).open(&system).unwrap();
    file.set_len(HEADER as u64 + 19).unwrap();
    drop(file);

    let recovery = Store::open(profile.path()).unwrap().take_recovery();
    assert_eq!(recovery.sessions, []);
    assert_eq!(recovery.media_problems, [format!("{}-mic.caf", session.0)]);
    assert!(!stray.exists(), "only Turnlilt gives out such names");
    assert!(other.exists(), "not a name that Turnlilt gives out");
    assert_eq!(media_states(profile.path()), "retained,unavailable");

    fs::set_permissions(&mic, writable).unwrap();
    let recovery = Store::open(profile.path()).unwrap().take_recovery();
    assert_eq!(recovery, Recovery::default());
    assert_eq!(fs::metadata(&mic).unwrap().len(), HEADER as u64 + 20);
    fs::remove_file(&mic).unwrap();
    drop(Store::open(profile.path()).unwrap());
    assert_eq!(media_states(profile.path()), "unavailable,unavailable");
}

#[test]
fn a_kept_file_is_a_caf_file_with_an_open_end() {
    let (profile, mut store, session) = recording(KeepAudio::Days7);
    let loud = [0.0, 1.0, -1.0, 2.0, -2.0, 0.5];
    store
        .commit_progress(&session, &[part(Source::Mic, 6, 1, &loud)])
        .unwrap();
    let file = format!("{}-mic.caf", session.0);
    let bytes = fs::read(profile.path().join(MEDIA_DIR).join(file)).unwrap();
    let mut expected = b"caff\0\x01\0\0desc\0\0\0\0\0\0\0\x20".to_vec();
    expected.extend(48_000_f64.to_be_bytes());
    expected.extend(b"lpcm\0\0\0\x02\0\0\0\x02\0\0\0\x01\0\0\0\x01\0\0\0\x10data");
    expected.extend([0xff; 8]);
    expected.extend([0; 4]);
    for sample in [0_i16, 32767, -32767, 32767, -32767, 16384] {
        expected.extend(sample.to_le_bytes());
    }
    assert_eq!(bytes, expected);
}

// ---- Outcomes and refused requests ----

#[test]
fn stored_offsets_decide_the_outcome() {
    use Outcome::{Failed, Recoverable, Saved};
    // Committed microphone frames, its cutoff, a fault reported by the caller, and the outcome.
    for (frame, cutoff, incomplete, expected) in [
        (100, 100, false, Saved),
        (100, 100, true, Recoverable),
        (60, 100, false, Recoverable),
        (0, 100, true, Failed),
        (0, 0, false, Saved),
    ] {
        let (profile, mut store, session) = recording(KeepAudio::Days7);
        if frame > 0 {
            let mic = samples(Source::Mic, 0..frame);
            store
                .commit_progress(&session, &[part(Source::Mic, frame, 6, &mic)])
                .unwrap();
        }
        let cutoffs = [(Source::Mic, cutoff), (Source::System, 0)];
        let (finished, _) = store
            .finalize(&session, &end(&cutoffs), incomplete)
            .unwrap();
        assert_eq!(finished.outcome, expected);
        assert_eq!(finished.saved_ns, if frame > 0 { 6 * MS } else { 0 });
        drop(store);
        let tail = text(
            profile.path(),
            "SELECT group_concat(concat_ws(' ', source, start_frame, end_frame, reason))
             FROM gaps",
        );
        let missing = format!("mic {frame} {cutoff} interrupted");
        assert_eq!(tail, if frame < cutoff { &missing } else { "" });
        let files = fs::read_dir(profile.path().join(MEDIA_DIR)).unwrap();
        assert_eq!(files.count(), usize::from(frame > 0), "none without audio");
        let recovery = Store::open(profile.path()).unwrap().take_recovery();
        assert_eq!(recovery, Recovery::default(), "a finished session is final");
    }
}

#[test]
fn an_input_that_did_not_open_is_a_gap_and_the_meeting_is_saved() {
    let profile = TempDir::new().unwrap();
    let mut store = Store::open(profile.path()).unwrap();
    store.set_keep_audio(KeepAudio::Days7).unwrap();
    let origin = Origin::SwitchMeeting { title: "Note" };
    let session = store.create_attempt(origin, &BOTH, T0).unwrap().session;
    store.begin_recording(&session, &OPENED[1..], T0).unwrap();
    let late = [part(Source::Mic, 1, 1, &[0.0])];
    let refused = store.commit_progress(&session, &late);
    assert_eq!(code(refused), ErrorCode::RequestInvalid);
    let (finished, _) = store
        .finalize(&session, &end(&[(Source::System, 0)]), false)
        .unwrap();
    assert_eq!(finished.outcome, Outcome::Saved);
    drop(store);
    let gaps = "SELECT group_concat(concat_ws(' ', source, start_frame, reason)) FROM gaps";
    assert_eq!(text(profile.path(), gaps), "mic 0 not_opened");
}

#[test]
fn an_empty_attempt_disappears_and_an_earlier_session_stays() {
    let profile = TempDir::new().unwrap();
    let mut store = Store::open(profile.path()).unwrap();
    let count = |store: &Store, table: &str| -> i64 {
        store
            .conn
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
    };
    let start = Origin::Start { title: "First" };
    let first = store.create_attempt(start, &BOTH, T0).unwrap();
    store.delete_attempt(&first.session).unwrap();
    for table in ["notes", "sessions", "session_inputs"] {
        assert_eq!(count(&store, table), 0, "{table}");
    }

    let kept = store.create_attempt(start, &BOTH, T0).unwrap();
    store
        .begin_recording(&kept.session, &OPENED[..1], T0)
        .unwrap();
    let refused = store.delete_attempt(&kept.session);
    assert_eq!(code(refused), ErrorCode::RequestInvalid, "it recorded");
    for origin in [
        Origin::Resume { note: &kept.note },
        Origin::SwitchFolder { note: &kept.note },
    ] {
        let next = store.create_attempt(origin, &BOTH, T0).unwrap();
        assert_eq!(next.note, kept.note);
        assert_ne!(next.session, kept.session);
        store.delete_attempt(&next.session).unwrap();
        assert_eq!((count(&store, "notes"), count(&store, "sessions")), (1, 1));
    }
    let resume = Origin::Resume { note: &kept.note };
    store.create_attempt(resume, &BOTH, T0).unwrap();
    let other = store.create_attempt(start, &BOTH, T0).unwrap();
    assert_ne!(other.note, kept.note);
    drop(store);

    // Recovery deletes both empty attempts, and only the note that has nothing else.
    drop(Store::open(profile.path()).unwrap());
    let left = "SELECT group_concat(concat_ws(' ', notes.id, sessions.id, ordinal, state))
                FROM notes LEFT JOIN sessions ON note_id = notes.id";
    let (note, session) = (&kept.note.0, &kept.session.0);
    assert_eq!(
        text(profile.path(), left),
        format!("{note} {session} 1 failed")
    );
}

#[test]
fn requests_that_do_not_fit_the_session_are_refused() {
    let (profile, mut store, session) = recording(KeepAudio::Days7);
    commit_both(&mut store, &session, 100);
    let unknown = SessionId("unknown".into());
    let missing = NoteId("unknown".into());
    let ten = samples(Source::Mic, 100..110);
    let overflow = |start_frame, end_frame| {
        [Overflow {
            start_frame,
            end_frame,
            start_ns: 11 * MS,
            end_ns: 12 * MS,
        }]
    };
    let refused = |result: Result<(), CoreError>, what: &str| {
        assert_eq!(code(result), ErrorCode::RequestInvalid, "{what}");
    };
    let resume = Origin::Resume { note: &missing };
    let result = store.create_attempt(resume, &BOTH, T0).map(drop);
    refused(result, "a note that does not exist");
    let start = Origin::Start { title: "" };
    let result = store.create_attempt(start, &[], T0).map(drop);
    refused(result, "no input");
    let result = store.begin_recording(&session, &OPENED, T0);
    refused(result, "started twice");
    refused(store.stop(&unknown, &end(&[])), "an unknown session");
    let mut commit = |frame, samples: &[f32], overflows: &[Overflow], what: &str| {
        let part = Progress {
            overflows,
            ..part(Source::Mic, frame, 12, samples)
        };
        refused(store.commit_progress(&session, &[part]), what);
    };
    commit(99, &[], &[], "an offset that goes back");
    commit(111, &ten, &[], "less audio than frames");
    commit(110, &ten, &overflow(102, 104), "more audio than frames");
    commit(110, &ten, &overflow(90, 95), "a gap in committed audio");
    commit(110, &ten, &overflow(105, 120), "a gap across the end");
    commit(100, &ten, &[], "audio without frames");

    // Frames lost after the last accepted one are known before the next one arrives.
    let lost = Progress {
        overflows: &overflow(100, 105),
        ..part(Source::Mic, 100, 10, &[])
    };
    store.commit_progress(&session, &[lost]).unwrap();
    store
        .commit_progress(&session, &[part(Source::Mic, 115, 12, &ten)])
        .unwrap();

    store
        .stop(&session, &end(&[(Source::Mic, 120), (Source::System, 100)]))
        .unwrap();
    // A second Stop cannot move the cutoff.
    store.stop(&session, &end(&[(Source::Mic, 900)])).unwrap();
    let six = samples(Source::Mic, 115..121);
    let result = store.commit_progress(&session, &[part(Source::Mic, 121, 13, &six)]);
    refused(result, "a frame after the cutoff");
    let result = store.end_input(&session, Source::System, 100, 0);
    refused(result, "an input that already ended");
    let (finished, _) = store.finalize(&session, &end(&[]), false).unwrap();
    assert_eq!(finished.outcome, Outcome::Recoverable);
    let result = store.finalize(&session, &end(&[]), false).map(drop);
    refused(result, "a finished session");
    let result = store.commit_progress(&session, &[part(Source::Mic, 120, 13, &six[..5])]);
    refused(result, "a commit after the end");
    drop(store);
    let sessions = "SELECT CAST(count(*) AS TEXT) FROM sessions";
    assert_eq!(
        text(profile.path(), sessions),
        "1",
        "refusals store nothing"
    );
}

/// For the tests of the runtime.
impl Store {
    /// The committed offset of this source in the newest session.
    pub(crate) fn committed(&self, source: Source) -> u64 {
        let query = "SELECT committed FROM session_inputs JOIN sessions ON id = session_id
             WHERE source = ?1 ORDER BY sessions.rowid DESC LIMIT 1";
        let committed = self.conn.query_row(query, [source], |row| row.get(0));
        i64::cast_unsigned(committed.unwrap())
    }

    /// Makes every write fail, as on a full disk.
    pub(crate) fn fail_writes(&self, fail: bool) {
        self.conn.pragma_update(None, "query_only", fail).unwrap();
    }
}
