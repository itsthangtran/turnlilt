mod library;
mod transcripts;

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
    store.begin_recording(&session, &OPENED, false, T0).unwrap();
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
        2 => store.begin_recording(session, &OPENED, false, T0),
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
                cause: LossCause::Dropped,
            }];
            let part = Progress {
                overflows: &lost,
                ..part(Source::Mic, 250, 25, &samples)
            };
            store.commit_progress(session, &[part])
        }
        5 => store.end_input(session, Source::System, 150, (150, 15 * MS)),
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

/// The samples that a file must begin with for a committed offset.
fn kept(source: Source, frame: u64) -> Vec<u8> {
    (0..frame)
        .filter(|frame| source == Source::System || !(150..180).contains(frame))
        .flat_map(|frame| value(source, frame).to_le_bytes())
        .collect()
}

/// Every file that the store calls retained holds at least the committed audio. Once `settled`,
/// no other file is left.
fn assert_audio(profile: &Path, settled: bool) {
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
        let bytes = fs::read(dir.join(&file)).unwrap();
        let audio = &bytes[HEADER..];
        assert!(audio.starts_with(&expected), "{file} lacks committed audio");
        names.push(file);
    }
    if settled && let Ok(files) = fs::read_dir(dir) {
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

fn assert_nothing_to_repair(profile: &Path) {
    let again = Store::open(profile).unwrap().take_recovery();
    assert_eq!(again.sessions, [], "only once");
    assert_eq!(again.media_problems, Vec::<String>::new());
    // Audio of which nothing was committed is reported every time.
    let nothing = (committed(profile, "mic"), committed(profile, "system")) == (0, 0);
    assert!(nothing || again.unlisted.is_empty(), "{again:?}");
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
    assert_nothing_to_repair(profile);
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
                assert_nothing_to_repair(&profile);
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
    assert!(file.len() >= HEADER as u64 + frame * 2);
}

#[test]
fn after_a_failed_finalize_a_late_commit_and_another_finalize_work() {
    let (profile, mut store, session) = recording(KeepAudio::Days7);
    commit_both(&mut store, &session, 100);
    let cutoffs = [(Source::Mic, 110), (Source::System, 100)];
    // The last step comes right before the commit of the transaction.
    PLAN.set(Some((3, Mode::Fail)));
    let failed = store.finalize(&session, &end(&cutoffs), false);
    assert_eq!(code(failed), ErrorCode::StoreWriteFailed);
    assert_eq!(PLAN.take().map(|(left, _)| left), None);
    let late = samples(Source::Mic, 100..110);
    store
        .commit_progress(&session, &[part(Source::Mic, 110, 11, &late)])
        .unwrap();
    let (finished, _) = store.finalize(&session, &end(&cutoffs), false).unwrap();
    assert_eq!(finished.outcome, Outcome::Saved);
    drop(store);
    assert_eq!(committed(profile.path(), "mic"), 110);
    let file = format!("{}-mic.caf", session.0);
    let bytes = fs::read(profile.path().join(MEDIA_DIR).join(file)).unwrap();
    let last: Vec<_> = (0..110)
        .flat_map(|frame| value(Source::Mic, frame).to_le_bytes())
        .collect();
    assert_eq!(&bytes[HEADER..], last);
}

#[test]
fn repeating_a_successful_commit_changes_nothing() {
    let (profile, mut store, session) = recording(KeepAudio::Days7);
    let mic = samples(Source::Mic, (0..50).chain(80..100));
    let lost = |start_frame, end_frame| {
        [Overflow {
            start_frame,
            end_frame,
            start_ns: 5 * MS,
            end_ns: 8 * MS,
            cause: LossCause::Dropped,
        }]
    };
    let with_gap = Progress {
        overflows: &lost(50, 80),
        ..part(Source::Mic, 100, 10, &mic)
    };
    let only_a_gap = Progress {
        overflows: &lost(100, 120),
        ..part(Source::Mic, 100, 10, &[])
    };
    for part in [with_gap, only_a_gap] {
        for _ in 0..3 {
            store.commit_progress(&session, &[part]).unwrap();
        }
    }
    let next = samples(Source::Mic, 120..130);
    let after = Progress {
        overflows: &lost(100, 120),
        ..part(Source::Mic, 130, 13, &next)
    };
    for _ in 0..2 {
        store.commit_progress(&session, &[after]).unwrap();
    }
    drop(store);
    let gaps = "SELECT group_concat(start_frame || '-' || end_frame) FROM gaps";
    assert_eq!(text(profile.path(), gaps), "50-80,100-120");
    assert_eq!(committed(profile.path(), "mic"), 130);
    let file = format!("{}-mic.caf", session.0);
    let bytes = fs::read(profile.path().join(MEDIA_DIR).join(file)).unwrap();
    assert_eq!(bytes.len(), HEADER + 80 * 2);
}

#[test]
fn a_crashed_session_ends_at_its_last_commit_and_a_lost_device_leaves_a_gap() {
    let (profile, mut store, session) = recording(KeepAudio::Days7);
    let mic = samples(Source::Mic, 0..100);
    let hour = 3_600_000;
    store
        .commit_progress(&session, &[part(Source::Mic, 100, hour, &mic)])
        .unwrap();
    store
        .end_input(&session, Source::System, 0, (0, 5 * MS))
        .unwrap();
    drop(store);
    drop(Store::open(profile.path()).unwrap());
    let ended = "SELECT CAST(ended_at AS TEXT) FROM sessions";
    assert_eq!(text(profile.path(), ended), (T0 + hour).to_string());
    let expires = "SELECT CAST(max(expires_at) AS TEXT) FROM media";
    let due = T0 + hour + 7 * DAY;
    assert_eq!(text(profile.path(), expires), due.to_string());
    let gap = "SELECT concat_ws(' ', source, start_frame, end_frame, start_ns, end_ns)
               FROM gaps WHERE reason = 'device'";
    assert_eq!(text(profile.path(), gap), "system 0 5000000");
}

#[cfg(unix)]
#[test]
fn a_crashed_session_in_a_store_that_cannot_be_written_says_so() {
    use std::os::unix::fs::PermissionsExt;
    let (profile, mut store, session) = recording(KeepAudio::Off);
    commit_both(&mut store, &session, 10);
    drop(store);
    let file = profile.path().join(DATABASE_FILE);
    for (path, locked, open) in [
        (profile.path(), 0o555, 0o755),
        (file.as_path(), 0o444, 0o644),
    ] {
        let set = |mode| fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        set(locked);
        let result = Store::open(profile.path());
        set(open);
        assert_eq!(code(result), ErrorCode::StoreNotWritable);
        let state = "SELECT state FROM sessions";
        assert_eq!(text(profile.path(), state), "recording", "unchanged");
    }
    let recovery = Store::open(profile.path()).unwrap().take_recovery();
    assert_eq!(recovery.sessions[0].outcome, Outcome::Recoverable);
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
        store
            .begin_recording(&session, &OPENED[..1], false, T0)
            .unwrap();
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
fn opening_makes_rows_agree_with_files() {
    let (profile, mut store, session) = recording(KeepAudio::UntilDeleted);
    commit_both(&mut store, &session, 10);
    let cutoffs = [(Source::Mic, 10), (Source::System, 10)];
    store.finalize(&session, &end(&cutoffs), false).unwrap();
    drop(store);
    let dir = profile.path().join(MEDIA_DIR);
    let mic = dir.join(format!("{}-mic.caf", session.0));
    let system = dir.join(format!("{}-system.caf", session.0));
    let header_only = dir.join(format!("{}-mic.caf", "0".repeat(32)));
    let other = dir.join("holiday.caf");
    fs::write(&header_only, [0; HEADER]).unwrap();
    fs::write(&other, b"").unwrap();
    // One file is shorter than committed and one is elsewhere for now.
    let whole = fs::read(&system).unwrap();
    fs::write(&system, &whole[..HEADER + 19]).unwrap();
    let elsewhere = profile.path().join("elsewhere");
    fs::rename(&mic, &elsewhere).unwrap();

    let recovery = Store::open(profile.path()).unwrap().take_recovery();
    assert_eq!(recovery, Recovery::default());
    assert!(!header_only.exists(), "it holds no audio");
    assert!(other.exists(), "not a name that Turnlilt gives out");
    assert_eq!(media_states(profile.path()), "unavailable,unavailable");
    assert_eq!(fs::read(&system).unwrap(), &whole[..HEADER + 19]);

    fs::rename(&elsewhere, &mic).unwrap();
    drop(Store::open(profile.path()).unwrap());
    assert_eq!(media_states(profile.path()), "retained,unavailable");
}

// ---- Audio that the store does not know ----

/// Every file in the media folder with its content, by name.
fn media_files(profile: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<_> = fs::read_dir(profile.join(MEDIA_DIR))
        .unwrap()
        .map(|file| {
            let file = file.unwrap();
            let name = file.file_name().into_string().unwrap();
            (name, fs::read(file.path()).unwrap())
        })
        .collect();
    files.sort();
    files
}

/// Opens twice, expires everything, and checks that the audio is untouched and reported.
fn assert_kept_and_reported(profile: &Path, audio: &[(String, Vec<u8>)], what: &str) {
    for _ in 0..2 {
        let mut store = Store::open(profile).unwrap();
        let mut recovery = store.take_recovery();
        recovery.unlisted.sort_by(|a, b| a.name.cmp(&b.name));
        let reported: Vec<_> = recovery
            .unlisted
            .iter()
            .map(|file| (file.name.clone(), file.bytes))
            .collect();
        let expected: Vec<_> = audio
            .iter()
            .map(|(name, bytes)| (name.clone(), bytes.len() as u64))
            .collect();
        assert_eq!(reported, expected, "{what}");
        assert!(recovery.unlisted.iter().all(|file| file.modified.is_some()));
        assert_eq!(recovery.media_problems, Vec::<String>::new(), "{what}");
        assert_eq!(store.expire_media(i64::MAX).unwrap(), Expiry::default());
        assert_eq!(media_files(profile), audio, "{what}");
    }
}

#[test]
fn audio_survives_a_store_that_does_not_know_it() {
    type Change = fn(&Path);
    let cases: [(&str, Change); 4] = [
        ("the version 2 backup", |profile| {
            let backup = profile.join(format!("{DATABASE_FILE}.v2-backup"));
            fs::copy(backup, profile.join(DATABASE_FILE)).unwrap();
        }),
        ("an older copy", |profile| {
            fs::copy(profile.join("older"), profile.join(DATABASE_FILE)).unwrap();
        }),
        ("no store", |profile| {
            fs::remove_file(profile.join(DATABASE_FILE)).unwrap();
        }),
        ("an empty store file", |profile| {
            fs::write(profile.join(DATABASE_FILE), b"").unwrap();
        }),
    ];
    for (what, change) in cases {
        let profile = super::tests::old_store(2);
        let profile = profile.path();
        drop(Store::open(profile).unwrap());
        fs::copy(profile.join(DATABASE_FILE), profile.join("older")).unwrap();
        let mut store = Store::open(profile).unwrap();
        store.set_keep_audio(KeepAudio::UntilDeleted).unwrap();
        let session = begin(&mut store);
        commit_both(&mut store, &session, 1);
        let cutoffs = [(Source::Mic, 1), (Source::System, 1)];
        store.finalize(&session, &end(&cutoffs), false).unwrap();
        drop(store);
        let audio = media_files(profile);
        assert_eq!(audio.len(), 2);
        change(profile);
        assert_kept_and_reported(profile, &audio, what);
    }
}

#[test]
fn a_copy_of_the_store_from_the_middle_of_a_recording_does_not_shorten_it() {
    for committed in [0, 10] {
        let (profile, mut store, session) = recording(KeepAudio::UntilDeleted);
        if committed > 0 {
            commit_both(&mut store, &session, committed);
        }
        drop(store);
        // The recording went on for eleven seconds after the copy.
        for (name, _) in media_files(profile.path()) {
            fs::OpenOptions::new()
                .append(true)
                .open(profile.path().join(MEDIA_DIR).join(name))
                .unwrap()
                .write_all(&vec![7; RATE as usize * 2 * 11])
                .unwrap();
        }
        let audio = media_files(profile.path());
        assert_kept_and_reported(profile.path(), &audio, "a longer recording");
        assert_eq!(media_states(profile.path()), "retained,retained");
    }
}

#[test]
fn a_recording_longer_than_its_row_expires_as_a_whole_with_its_row() {
    let (profile, mut store, session) = recording(KeepAudio::Days7);
    commit_both(&mut store, &session, 10);
    drop(store);
    for (name, _) in media_files(profile.path()) {
        fs::OpenOptions::new()
            .append(true)
            .open(profile.path().join(MEDIA_DIR).join(name))
            .unwrap()
            .write_all(&vec![7; RATE as usize * 2 * 11])
            .unwrap();
    }
    let audio = media_files(profile.path());
    let mut store = Store::open(profile.path()).unwrap();
    assert_eq!(store.take_recovery().unlisted.len(), 2);
    let query = "SELECT max(expires_at) FROM media";
    let due: i64 = store.conn.query_row(query, [], |row| row.get(0)).unwrap();
    assert_eq!(store.expire_media(due - 1).unwrap(), Expiry::default());
    assert_eq!(media_files(profile.path()), audio);
    let expiry = store.expire_media(due).unwrap();
    assert_eq!((expiry.deleted, expiry.failed), (2, vec![]));
    assert_eq!(media_files(profile.path()), []);
}

#[test]
fn audio_of_a_session_without_a_commit_is_reported() {
    let (profile, mut store, session) = recording(KeepAudio::UntilDeleted);
    // The audio of the microphone is written before the other part fails the whole commit.
    let ten = samples(Source::Mic, 0..10);
    let parts = [
        part(Source::Mic, 10, 1, &ten),
        part(Source::System, 5, 1, &ten),
    ];
    let failed = store.commit_progress(&session, &parts);
    assert_eq!(code(failed), ErrorCode::RequestInvalid);
    let cutoffs = [(Source::Mic, 10), (Source::System, 0)];
    let (finished, _) = store.finalize(&session, &end(&cutoffs), true).unwrap();
    assert_eq!(finished.outcome, Outcome::Failed);
    drop(store);
    let audio = media_files(profile.path());
    let sizes: Vec<_> = audio.iter().map(|(_, bytes)| bytes.len()).collect();
    assert_eq!(sizes, [HEADER + 20]);
    assert_kept_and_reported(profile.path(), &audio, "a failed session");
}

#[test]
fn a_deleted_row_still_deletes_its_file() {
    let (profile, mut store, session) = recording(KeepAudio::Days7);
    commit_both(&mut store, &session, 10);
    let cutoffs = [(Source::Mic, 10), (Source::System, 10)];
    store.finalize(&session, &end(&cutoffs), false).unwrap();
    let audio = media_files(profile.path());
    store.expire_media(i64::MAX).unwrap();
    drop(store);
    // For example from a backup of the folder.
    let path = profile.path().join(MEDIA_DIR).join(&audio[0].0);
    fs::write(&path, &audio[0].1).unwrap();
    let recovery = Store::open(profile.path()).unwrap().take_recovery();
    assert_eq!(recovery, Recovery::default());
    assert!(!path.exists());
}

#[cfg(unix)]
#[test]
fn no_file_operation_follows_a_link_or_leaves_the_media_folder() {
    use std::os::unix::fs::symlink;
    let finished = || {
        let (profile, mut store, session) = recording(KeepAudio::Days7);
        commit_both(&mut store, &session, 10);
        let cutoffs = [(Source::Mic, 10), (Source::System, 10)];
        store.finalize(&session, &end(&cutoffs), false).unwrap();
        (profile, store, format!("{}-mic.caf", session.0))
    };
    let content = vec![5; 5_000];

    // A link in place of a recording, found by expiry and at open.
    let (profile, mut store, name) = finished();
    let outside = profile.path().join("outside");
    fs::write(&outside, &content).unwrap();
    let recording = profile.path().join(MEDIA_DIR).join(&name);
    fs::remove_file(&recording).unwrap();
    symlink(&outside, &recording).unwrap();
    let expiry = store.expire_media(i64::MAX).unwrap();
    assert_eq!((expiry.deleted, expiry.failed), (1, vec![name.clone()]));
    drop(store);
    let recovery = Store::open(profile.path()).unwrap().take_recovery();
    assert_eq!(recovery.media_problems, [name.as_str()]);
    assert_eq!(media_states(profile.path()), "retained,deleted");
    assert!(recording.is_symlink() && fs::read(&outside).unwrap() == content);

    // The folder becomes a link while the store is open, which only a check at each use sees.
    let (profile, mut store, name) = finished();
    let folder = profile.path().join(MEDIA_DIR);
    let elsewhere = TempDir::new().unwrap();
    let moved = elsewhere.path().join("moved");
    fs::rename(&folder, &moved).unwrap();
    let victim = moved.join(format!("{}-mic.caf", "0".repeat(32)));
    fs::write(&victim, b"").unwrap();
    symlink(&moved, &folder).unwrap();
    let before = fs::read_dir(&moved).unwrap().count();
    let expiry = store.expire_media(i64::MAX).unwrap();
    assert_eq!((expiry.deleted, expiry.failed.len()), (0, 2));
    let attempt = store
        .create_attempt(Origin::Start { title: "" }, &BOTH, T0)
        .unwrap();
    let refused = store.begin_recording(&attempt.session, &OPENED, false, T0);
    assert_eq!(code(refused), ErrorCode::StoreWriteFailed);
    drop(store);
    let recovery = Store::open(profile.path()).unwrap().take_recovery();
    assert!(recovery.media_problems.contains(&MEDIA_DIR.to_owned()));
    assert!(recovery.media_problems.contains(&name));
    assert_eq!(fs::read_dir(&moved).unwrap().count(), before);
    assert_eq!(media_states(profile.path()), "retained,retained");

    // A row that names a file outside. No version of Turnlilt writes such a row.
    let (profile, store, _) = finished();
    drop(store);
    let outside = profile.path().join("victim");
    fs::write(&outside, &content).unwrap();
    Connection::open(profile.path().join(DATABASE_FILE))
        .unwrap()
        .execute_batch("UPDATE media SET file = '../victim' WHERE source = 'mic'")
        .unwrap();
    let mut store = Store::open(profile.path()).unwrap();
    assert_eq!(store.take_recovery().media_problems, ["../victim"]);
    let expiry = store.expire_media(i64::MAX).unwrap();
    assert_eq!(expiry.failed, ["../victim"]);
    assert_eq!(fs::read(&outside).unwrap(), content);
}

/// A check before opening could be outrun. Opening itself must refuse what exists.
#[test]
fn creating_a_recording_never_opens_what_is_already_there() {
    let profile = TempDir::new().unwrap();
    let name = format!("{}-mic.caf", "0".repeat(32));
    let mut media = Media::new(profile.path());
    media.create(&name, RATE).unwrap();
    // A file without audio is left from a failed attempt and may be replaced.
    media.create(&name, RATE).unwrap();
    let path = profile.path().join(MEDIA_DIR).join(&name);
    fs::write(&path, [5; 5_000]).unwrap();
    assert!(media.create(&name, RATE).is_err());
    assert_eq!(fs::read(&path).unwrap(), [5; 5_000]);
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
    store
        .begin_recording(&session, &OPENED[1..], false, T0)
        .unwrap();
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

/// The app says that a voice is missing from this number on, and calls less than that short gaps.
#[test]
fn losses_close_together_count_as_one() {
    let steady = |count: i64, every, length| (0..count).map(|it| (it * every, length)).collect();
    type Losses = Vec<(i64, i64)>;
    let table: [(&str, Losses, u64); 6] = [
        (
            "a long one before a short one",
            vec![(0, 400), (5000, 14)],
            400,
        ),
        (
            "a short one before a long one",
            vec![(0, 14), (5000, 400)],
            400,
        ),
        ("half of everything", steady(30, 100, 50), 500),
        ("one buffer now and then", steady(5, 1000, 20), 20),
        ("just near", vec![(0, 50), (999, 50)], 100),
        ("not near", vec![(0, 50), (1000, 50)], 50),
    ];
    for (name, losses, expected) in table {
        let (_profile, mut store, session) = recording(KeepAudio::Off);
        let overflows: Vec<_> = losses
            .iter()
            .map(|(start, length)| Overflow {
                start_frame: (start * 10).cast_unsigned(),
                end_frame: ((start + length) * 10).cast_unsigned(),
                start_ns: start * MS,
                end_ns: (start + length) * MS,
                cause: LossCause::Dropped,
            })
            .collect();
        let progress = Progress {
            overflows: &overflows,
            ..part(Source::Mic, 60_000, 6000, &[])
        };
        store.commit_progress(&session, &[progress]).unwrap();
        let cutoffs = [(Source::Mic, 60_000), (Source::System, 0)];
        let (finished, _) = store.finalize(&session, &end(&cutoffs), false).unwrap();
        let [missing] = finished.missing[..] else {
            panic!("{name}: only the microphone lost audio");
        };
        let most = std::time::Duration::from_millis(expected);
        assert_eq!(missing.most_at_once, most, "{name}");
    }
}

#[test]
fn missing_audio_names_each_source_and_counts_every_moment_once() {
    use crate::session::{MissingAudio, Source as Input};
    let lost = |start_frame, end_frame, start, end| Overflow {
        start_frame,
        end_frame,
        start_ns: start * MS,
        end_ns: end * MS,
        cause: LossCause::Dropped,
    };
    let missing = |source, millis, most_at_once, whole| MissingAudio {
        source,
        length: std::time::Duration::from_millis(millis),
        most_at_once: std::time::Duration::from_millis(most_at_once),
        whole,
    };
    // The note says the same as the outcome, also after a restart.
    let assert_missing = |profile: &TempDir, finished: Finished, expected: &[MissingAudio]| {
        assert_eq!(finished.missing, expected);
        for _ in 0..2 {
            let store = Store::open(profile.path()).unwrap();
            let note = store.notes().unwrap().remove(0);
            assert_eq!(note.sessions[0].missing, expected);
        }
    };

    // The microphone lacks 5 to 8 ms and 10 to 14 ms. It ends at 12 ms, and the meeting at 40 ms.
    let (profile, mut store, session) = recording(KeepAudio::Off);
    let within = Progress {
        overflows: &[lost(50, 80, 5, 8)],
        ..part(Source::Mic, 100, 10, &[])
    };
    let after = Progress {
        overflows: &[lost(100, 120, 10, 14)],
        ..part(Source::Mic, 100, 10, &[])
    };
    for part in [within, after, part(Source::System, 100, 40, &[])] {
        store.commit_progress(&session, &[part]).unwrap();
    }
    store
        .end_input(&session, Source::Mic, 100, (100, 12 * MS))
        .unwrap();
    let cutoffs = [(Source::System, 100)];
    let (finished, _) = store.finalize(&session, &end(&cutoffs), false).unwrap();
    assert_eq!(finished.outcome, Outcome::Saved);
    drop(store);
    assert_missing(
        &profile,
        finished,
        &[missing(Input::Microphone, 33, 33, false)],
    );

    // The microphone never opened, and a crash cuts off system audio. The end is not counted.
    let profile = TempDir::new().unwrap();
    let mut store = Store::open(profile.path()).unwrap();
    let start = Origin::Start { title: "Note" };
    let session = store.create_attempt(start, &BOTH, T0).unwrap().session;
    store
        .begin_recording(&session, &OPENED[1..], false, T0)
        .unwrap();
    let system = Progress {
        overflows: &[lost(10, 20, 1, 3)],
        ..part(Source::System, 100, 40, &[])
    };
    store.commit_progress(&session, &[system]).unwrap();
    drop(store);
    let mut recovery = Store::open(profile.path()).unwrap().take_recovery();
    let expected = [
        missing(Input::Microphone, 40, 40, true),
        missing(Input::SystemAudio, 2, 2, false),
    ];
    assert_missing(&profile, recovery.sessions.remove(0), &expected);

    // A crash leaves one source with an earlier end than the other, which `saved_ns` shows.
    let (profile, mut store, session) = recording(KeepAudio::Off);
    let parts = [
        part(Source::Mic, 100, 20, &[]),
        part(Source::System, 100, 40, &[]),
    ];
    store.commit_progress(&session, &parts).unwrap();
    drop(store);
    let mut recovery = Store::open(profile.path()).unwrap().take_recovery();
    let finished = recovery.sessions.remove(0);
    assert_eq!(finished.saved_ns, 20 * MS);
    assert_missing(&profile, finished, &[]);

    // Nothing is missing when all sources end together.
    let (profile, mut store, session) = recording(KeepAudio::Off);
    for source in [Source::Mic, Source::System] {
        store.end_input(&session, source, 0, (0, 7 * MS)).unwrap();
    }
    let (finished, _) = store.finalize(&session, &end(&[]), false).unwrap();
    drop(store);
    assert_missing(&profile, finished, &[]);
}

#[test]
fn an_input_that_gave_only_silence_is_missing_from_then_on() {
    use crate::session::{MissingAudio, Source as Input};
    // System audio was accepted for 40 ms, but was silence from this frame and time.
    for (gap, length, whole) in [((60, 24 * MS), 16, false), ((0, 0), 40, true)] {
        let (profile, mut store, session) = recording(KeepAudio::Days7);
        let (mic, system) = (samples(Source::Mic, 0..100), vec![0.0; 100]);
        let parts = [
            part(Source::Mic, 100, 40, &mic),
            part(Source::System, 90, 36, &system[..90]),
        ];
        store.commit_progress(&session, &parts).unwrap();
        let late = store.end_input(&session, Source::System, 100, (101, 40 * MS));
        assert_eq!(code(late), ErrorCode::RequestInvalid, "after the cutoff");
        store.end_input(&session, Source::System, 100, gap).unwrap();
        // The last accepted frames still arrive, and the kept file has them.
        let rest = [part(Source::System, 100, 40, &system[90..])];
        store.commit_progress(&session, &rest).unwrap();
        let cutoffs = [(Source::Mic, 100)];
        let (finished, _) = store.finalize(&session, &end(&cutoffs), false).unwrap();
        assert_eq!(finished.outcome, Outcome::Saved);
        let missing = MissingAudio {
            source: Input::SystemAudio,
            length: std::time::Duration::from_millis(length),
            most_at_once: std::time::Duration::from_millis(length),
            whole,
        };
        assert_eq!(finished.missing, [missing]);
        drop(store);
        assert_eq!(media_states(profile.path()), "retained,retained");
        let sizes: Vec<_> = media_files(profile.path())
            .iter()
            .map(|(_, bytes)| bytes.len())
            .collect();
        assert_eq!(sizes, [HEADER + 200; 2]);
    }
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
        .begin_recording(&kept.session, &OPENED[..1], false, T0)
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
            cause: LossCause::Dropped,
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
    let result = store.begin_recording(&session, &OPENED, false, T0);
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
    let backwards = Overflow {
        end_ns: 0,
        ..overflow(100, 100)[0]
    };
    commit(110, &ten, &[backwards], "a gap whose time goes back");
    let twice = [BOTH[0], BOTH[0]];
    let result = store.create_attempt(start, &twice, T0).map(drop);
    refused(result, "an input twice");
    let attempt = store.create_attempt(start, &BOTH, T0).unwrap().session;
    let result = store.begin_recording(&attempt, &[(Source::Mic, 0)], false, T0);
    refused(result, "a rate of zero");
    store.delete_attempt(&attempt).unwrap();
    let result = store.stop(&session, &end(&[(Source::Mic, 99)]));
    refused(result, "a cutoff before what is committed");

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
    let result = store.end_input(&session, Source::System, 100, (100, 0));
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

    /// The state, reason and length in milliseconds of the newest session, once it has an end.
    pub(crate) fn stored_end(&self) -> Option<String> {
        let query = "SELECT state || ' ' || end_reason || ' ' || (ended_at - started_at)
             FROM sessions ORDER BY rowid DESC LIMIT 1";
        self.conn.query_row(query, [], |row| row.get(0)).unwrap()
    }

    /// Makes only this kind of write fail, for example `INSERT ON gaps`.
    pub(crate) fn refuse(&self, write: &str) {
        let trigger = format!(
            "CREATE TEMP TRIGGER refuse BEFORE {write} BEGIN SELECT raise(ABORT, 'refused'); END"
        );
        self.conn.execute_batch(&trigger).unwrap();
    }

    /// Takes [`Self::refuse`] back.
    pub(crate) fn allow(&self) {
        self.conn.execute_batch("DROP TRIGGER refuse").unwrap();
    }

    /// Makes every write fail, as on a full disk.
    pub(crate) fn fail_writes(&self, fail: bool) {
        self.conn.pragma_update(None, "query_only", fail).unwrap();
    }
}
