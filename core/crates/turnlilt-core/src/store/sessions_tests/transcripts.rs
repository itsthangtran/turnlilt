//! Words in the store: a meeting interrupted everywhere, refused requests, tails and expiry.

use super::*;
use crate::notes::{Note, SessionState};
use crate::transcript::{
    Gap, GapReason, Language, Segment, SegmentId, TranscriptPart, TranscriptView,
};

const SECRET: &str = "the merger is on Friday";

/// One frame per nanosecond keeps the times easy to read.
fn segment(id: u64, source: Source, frames: std::ops::Range<u64>, text: &str) -> Segment {
    Segment {
        id: SegmentId(id),
        source: source.into(),
        revision: 3,
        start_frame: frames.start,
        end_frame: frames.end,
        start_ns: frames.start as i64,
        end_ns: frames.end as i64,
        text: text.into(),
        language: Language::new("vi"),
        is_final: true,
    }
}

fn words(source: Source, through: u64, segments: &[Segment]) -> TranscriptPart {
    TranscriptPart {
        source: source.into(),
        through,
        segments: segments.to_vec(),
        gaps: Vec::new(),
    }
}

fn left_out(source: Source, frames: std::ops::Range<u64>, reason: GapReason) -> TranscriptPart {
    TranscriptPart {
        source: source.into(),
        through: frames.end,
        segments: Vec::new(),
        gaps: vec![Gap {
            source: source.into(),
            start_frame: frames.start,
            start_ns: frames.start as i64,
            end: Some((frames.end, frames.end as i64)),
            reason,
        }],
    }
}

/// Commits offsets, and audio when it is kept, from `from` to `to` for one source.
fn hear(
    store: &mut Store,
    session: &SessionId,
    source: Source,
    from: u64,
    to: u64,
) -> Result<(), CoreError> {
    let samples = samples(source, from..to);
    let progress = Progress {
        session_ns: to as i64,
        ..part(source, to, 0, &samples)
    };
    store.commit_progress(session, &[progress])
}

fn transcribing(keep_audio: KeepAudio) -> (TempDir, Store, SessionId) {
    let profile = TempDir::new().unwrap();
    let mut store = Store::open(profile.path()).unwrap();
    store.set_keep_audio(keep_audio).unwrap();
    let start = Origin::Start { title: "Note" };
    let session = store.create_attempt(start, &BOTH, T0).unwrap().session;
    store.begin_recording(&session, &OPENED, true, T0).unwrap();
    for source in [Source::Mic, Source::System] {
        hear(&mut store, &session, source, 0, 100).unwrap();
    }
    (profile, store, session)
}

fn newest(store: &Store) -> Note {
    let id = store.notes().unwrap().remove(0).id;
    store.note(&id).unwrap()
}

fn view(store: &Store) -> TranscriptView {
    newest(store).transcripts.remove(0)
}

fn texts(view: &TranscriptView) -> Vec<&str> {
    let texts = view.segments.iter().map(|segment| segment.text.as_str());
    texts.collect()
}

/// First frame of the incomplete tail of each source.
fn tails(view: &TranscriptView) -> [Option<u64>; 2] {
    [Source::Mic, Source::System].map(|source| {
        let mut tails = view.gaps.iter().filter(|gap| {
            gap.source == source.into() && gap.reason == GapReason::Incomplete && gap.end.is_none()
        });
        let first = tails.next().map(|gap| gap.start_frame);
        assert_eq!(tails.next(), None, "one tail for each source");
        first
    })
}

// ---- One meeting, interrupted everywhere ----

const OPERATIONS: usize = 10;

fn operation(
    store: &mut Store,
    session: &mut Option<SessionId>,
    index: usize,
) -> Result<(), CoreError> {
    if index == 0 {
        let start = Origin::Start { title: "Note" };
        *session = Some(store.create_attempt(start, &BOTH, T0)?.session);
        return Ok(());
    }
    let session = session.as_ref().unwrap();
    let (mic, system) = (Source::Mic, Source::System);
    match index {
        1 => store.begin_recording(session, &OPENED, true, T0),
        2 => {
            let (first, second) = (samples(mic, 0..100), samples(system, 0..100));
            let parts = [part(mic, 100, 1, &first), part(system, 100, 1, &second)];
            store.commit_progress(session, &parts)
        }
        3 => store.commit_transcript(
            session,
            &[
                words(mic, 95, &[segment(1, mic, 10..90, "one")]),
                left_out(system, 0..100, GapReason::QueueFull),
            ],
        ),
        4 => {
            let (first, second) = (samples(mic, 100..250), samples(system, 100..150));
            let parts = [part(mic, 250, 2, &first), part(system, 150, 2, &second)];
            store.commit_progress(session, &parts)
        }
        5 => store.commit_transcript(
            session,
            &[words(system, 150, &[segment(3, system, 100..140, "two")])],
        ),
        6 => store.stop(session, &end(&[(mic, 250), (system, 150)])),
        7 => store.commit_transcript(
            session,
            &[words(mic, 250, &[segment(2, mic, 200..250, "three")])],
        ),
        8 => {
            let (finished, _) = store.finalize(session, &end(&[]), false)?;
            assert_eq!(finished.outcome, Outcome::Saved);
            Ok(())
        }
        9 => store.expire_media(T0 + 40 + 7 * DAY).map(drop),
        _ => unreachable!(),
    }
}

fn assert_words(store: &Store, done: usize) {
    if done < 2 {
        assert_eq!(store.notes().unwrap(), []);
        return;
    }
    let view = view(store);
    let expected: &[&str] = match done {
        ..=3 => &[],
        4..=5 => &["one"],
        6..=7 => &["one", "two"],
        _ => &["one", "two", "three"],
    };
    assert_eq!(texts(&view), expected, "after {done} operations");
    let expected = match done {
        ..=3 => [Some(0), Some(0)],
        4..=5 => [Some(95), Some(100)],
        6 => [Some(95), Some(150)],
        7 => [Some(95), None],
        _ => [None, None],
    };
    assert_eq!(tails(&view), expected, "after {done} operations");
    let lost = view
        .gaps
        .iter()
        .filter(|gap| gap.reason == GapReason::QueueFull);
    assert_eq!(lost.count(), usize::from(done > 3));
}

/// Does nothing on its own. The next test runs it in a process of its own, which dies at a step.
#[test]
fn transcript_child() {
    let Some(root) = std::env::var_os(CHILD_ROOT) else {
        return;
    };
    let root = PathBuf::from(root);
    let mut store = Store::open(&root.join("profile")).unwrap();
    let at = std::env::var(CHILD_STEP).unwrap().parse().unwrap();
    PLAN.set(Some((at, Mode::Die)));
    let mut done = fs::File::create(root.join("done")).unwrap();
    let mut session = None;
    for index in 0..OPERATIONS {
        operation(&mut store, &mut session, index).unwrap();
        done.write_all(b".").unwrap();
    }
}

#[test]
fn a_crash_at_every_step_leaves_the_committed_words() {
    for keep_audio in [KeepAudio::Off, KeepAudio::Days7] {
        let mut seen = [false; OPERATIONS];
        for step in 0.. {
            let root = TempDir::new().unwrap();
            let profile = root.path().join("profile");
            let mut store = Store::open(&profile).unwrap();
            store.set_keep_audio(keep_audio).unwrap();
            drop(store);
            let name = "store::sessions_tests::transcripts::transcript_child";
            let step = step.to_string();
            let child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", name])
                .envs([
                    (CHILD_ROOT, root.path().as_os_str()),
                    (CHILD_STEP, step.as_ref()),
                ])
                .output()
                .unwrap();
            let log = String::from_utf8_lossy(&child.stdout);
            assert!(!log.contains("panicked"), "step {step}: {log}");
            let done = fs::read(root.path().join("done")).unwrap().len();
            if child.status.success() {
                assert_eq!(done, OPERATIONS);
                break;
            }
            seen[done] = true;
            let mut store = Store::open(&profile).unwrap();
            let recovery = store.take_recovery();
            let outcomes: Vec<_> = recovery.sessions.iter().map(|s| s.outcome).collect();
            let expected: &[Outcome] = match (done, keep_audio) {
                (0..=1 | 9.., _) => &[],
                // Without audio and words nothing can be recovered.
                (2, _) | (3, KeepAudio::Off) => &[Outcome::Failed],
                _ => &[Outcome::Recoverable],
            };
            assert_eq!(outcomes, expected, "after {done} operations");
            assert_words(&store, done);
            if let Some(finished) = recovery.sessions.first() {
                let session = &newest(&store).summary.sessions[0];
                assert_eq!(session.saved_ns, finished.saved_ns);
            }
            drop(store);
            assert_words(&Store::open(&profile).unwrap(), done);
        }
        assert!(seen.iter().all(|seen| *seen), "{seen:?}");
    }
}

#[test]
fn a_failure_at_every_step_changes_no_words_and_can_be_repeated() {
    for failure in 0.. {
        let profile = TempDir::new().unwrap();
        let mut store = Store::open(profile.path()).unwrap();
        let mut session = None;
        let mut failed = false;
        PLAN.set(Some((failure, Mode::Fail)));
        for index in 0..OPERATIONS {
            if let Err(error) = operation(&mut store, &mut session, index) {
                assert_eq!(error.code(), ErrorCode::StoreWriteFailed);
                failed = true;
                operation(&mut store, &mut session, index).unwrap();
            }
        }
        PLAN.set(None);
        assert_words(&store, OPERATIONS);
        if !failed {
            assert!(failure > 20, "{failure}");
            break;
        }
    }
}

// ---- Finals, tails and audio ----

#[test]
fn a_stored_final_is_never_replaced() {
    let (_profile, mut store, session) = transcribing(KeepAudio::Off);
    let (mic, system) = (Source::Mic, Source::System);
    let first = [words(mic, 60, &[segment(1, mic, 10..50, "one")])];
    store.commit_transcript(&session, &first).unwrap();
    let before = view(&store);
    // The caller may not know that the commit landed.
    store.commit_transcript(&session, &first).unwrap();
    assert_eq!(view(&store), before);
    let mut partial = words(mic, 90, &[segment(2, mic, 60..80, "x")]);
    partial.segments[0].is_final = false;
    let mut backwards = words(mic, 90, &[segment(2, mic, 60..80, "x")]);
    backwards.segments[0].end_ns = 0;
    let mut endless = left_out(mic, 60..90, GapReason::QueueFull);
    endless.gaps[0].end = None;
    for (part, what) in [
        (
            words(mic, 60, &[segment(2, mic, 10..50, "x")]),
            "another result for stored audio",
        ),
        (
            words(mic, 90, &[segment(1, mic, 60..80, "x")]),
            "a used ID in a new place",
        ),
        (
            words(mic, 90, &[segment(2, mic, 40..80, "x")]),
            "a range that is stored",
        ),
        (
            words(mic, 90, &[segment(2, mic, 60..91, "x")]),
            "a range past the part",
        ),
        (
            words(mic, 101, &[segment(2, mic, 60..80, "x")]),
            "text ahead of its audio",
        ),
        (words(mic, 59, &[]), "an offset that goes back"),
        (
            words(mic, 90, &[segment(2, system, 60..80, "x")]),
            "the other source",
        ),
        (
            words(mic, 90, &[segment(2, mic, 80..80, "x")]),
            "a segment without frames",
        ),
        (partial, "a partial"),
        (backwards, "time that goes back"),
        (endless, "a gap without an end"),
        (
            left_out(mic, 60..90, GapReason::AudioLost),
            "a gap that belongs to the capture",
        ),
    ] {
        // The other source is fine, and must not be stored either.
        let good = words(system, 50, &[segment(9, system, 0..50, "good")]);
        let result = store.commit_transcript(&session, &[good, part]);
        assert_eq!(code(result), ErrorCode::RequestInvalid, "{what}");
        assert_eq!(view(&store), before, "{what}");
    }
    let cutoffs = [(mic, 100), (system, 100)];
    store.finalize(&session, &end(&cutoffs), true).unwrap();
    let late = words(mic, 100, &[segment(2, mic, 60..80, "late")]);
    let result = store.commit_transcript(&session, &[late]);
    assert_eq!(code(result), ErrorCode::RequestInvalid);
    assert_eq!(texts(&view(&store)), ["one"]);

    let (_profile, mut store, silent) = recording(KeepAudio::Off);
    commit_both(&mut store, &silent, 100);
    let result = store.commit_transcript(&silent, &[words(mic, 90, &[])]);
    assert_eq!(code(result), ErrorCode::RequestInvalid, "no transcript");
}

#[test]
fn only_a_finished_transcript_is_saved() {
    use GapReason::{EngineFailed, NoEngine};
    use Outcome::{Recoverable, Saved};
    let mic = Source::Mic;
    let one = || segment(1, mic, 10..50, "one");
    for (part, expected, tail, saved_ns) in [
        // Quiet up to the cutoff is finished, and so is a stated gap.
        (words(mic, 100, &[one()]), Saved, None, 100),
        (left_out(mic, 0..100, EngineFailed), Saved, None, 100),
        (left_out(mic, 0..100, NoEngine), Saved, None, 100),
        (words(mic, 60, &[one()]), Recoverable, Some(60), 50),
        (words(mic, 99, &[one()]), Recoverable, Some(99), 50),
    ] {
        let (_profile, mut store, session) = transcribing(KeepAudio::Off);
        let quiet = words(Source::System, 100, &[]);
        store.commit_transcript(&session, &[part, quiet]).unwrap();
        let cutoffs = [(mic, 100), (Source::System, 100)];
        // The caller does not know about the tail. The stored offsets do.
        let (finished, _) = store.finalize(&session, &end(&cutoffs), false).unwrap();
        assert_eq!(finished.outcome, expected);
        assert_eq!(finished.saved_ns, saved_ns);
        assert_eq!(tails(&view(&store)), [tail, None]);
        let state = newest(&store).summary.sessions[0].state;
        let saved = expected == Saved;
        assert_eq!(state == SessionState::Saved, saved);
        assert_eq!(state == SessionState::Recoverable, !saved);
    }
}

#[test]
fn lost_audio_and_missing_words_show_one_tail_for_each_source() {
    let (_profile, mut store, session) = transcribing(KeepAudio::Off);
    let part = words(Source::Mic, 60, &[segment(1, Source::Mic, 10..50, "one")]);
    store.commit_transcript(&session, &[part]).unwrap();
    // Audio is missing from frame 100, and words already from 60 and 0.
    let cutoffs = [(Source::Mic, 120), (Source::System, 120)];
    store.finalize(&session, &end(&cutoffs), true).unwrap();
    assert_eq!(tails(&view(&store)), [Some(60), Some(0)]);
}

#[test]
fn words_stay_when_the_audio_expires_or_disappears() {
    let (profile, mut store, session) = transcribing(KeepAudio::Days7);
    let mic = segment(1, Source::Mic, 10..50, "Đừng gửi hôm nay");
    let parts = [
        words(Source::Mic, 100, &[mic]),
        words(Source::System, 100, &[]),
    ];
    store.commit_transcript(&session, &parts).unwrap();
    let cutoffs = [(Source::Mic, 100), (Source::System, 100)];
    store.finalize(&session, &end(&cutoffs), false).unwrap();
    let before = newest(&store);
    assert_eq!(texts(&before.transcripts[0]), ["Đừng gửi hôm nay"]);
    let segment = &before.transcripts[0].segments[0];
    assert_eq!(segment.language, Language::new("vi"));
    assert_eq!((segment.revision, segment.is_final), (3, true));

    let file = format!("{}-system.caf", session.0);
    fs::remove_file(profile.path().join(MEDIA_DIR).join(file)).unwrap();
    drop(store);
    let mut store = Store::open(profile.path()).unwrap();
    assert_eq!(newest(&store), before);
    let expiry = store.expire_media(T0 + 40 + 7 * DAY).unwrap();
    assert_eq!(expiry.deleted, 2);
    assert_eq!(newest(&store), before);
    drop(store);
    assert_eq!(newest(&Store::open(profile.path()).unwrap()), before);
}

#[test]
fn an_empty_attempt_leaves_no_words_and_notes_are_listed_newest_first() {
    let (_profile, mut store, first) = transcribing(KeepAudio::Off);
    let first_note = store.notes().unwrap()[0].id;
    assert_eq!(
        store.notes().unwrap()[0].sessions[0].state,
        SessionState::Recording
    );
    let cutoffs = [(Source::Mic, 100), (Source::System, 100)];
    store.stop(&first, &end(&cutoffs)).unwrap();
    let summary = store.notes().unwrap().remove(0);
    assert_eq!(summary.sessions[0].state, SessionState::Stopping);
    assert_eq!(summary.sessions[0].ended_at, Some(T0 + 40));
    store.finalize(&first, &end(&[]), true).unwrap();

    let start = Origin::Start { title: "Newer" };
    let newer = store.create_attempt(start, &BOTH, T0 + 1).unwrap();
    let resume = Origin::Resume {
        note: &first_note.into(),
    };
    let second = store.create_attempt(resume, &BOTH, T0 + 2).unwrap();
    let newer_note = (&newer.note).try_into().unwrap();
    let notes = store.notes().unwrap();
    let ids: Vec<_> = notes.iter().map(|note| note.id).collect();
    assert_eq!(ids, [newer_note, first_note]);
    assert_eq!(notes[0].title.as_str(), "Newer");
    let sessions: Vec<_> = notes[1]
        .sessions
        .iter()
        .map(|session| (session.id.into(), session.state))
        .collect();
    assert_eq!(
        sessions,
        [
            (first, SessionState::Failed),
            (second.session, SessionState::Preparing)
        ]
    );
    assert_eq!(store.note(&first_note).unwrap().transcripts.len(), 2);

    store.delete_attempt(&newer.session).unwrap();
    let gone = store.note(&newer_note);
    assert_eq!(code(gone), ErrorCode::RequestInvalid);
}

#[test]
fn words_never_reach_an_error_or_debug_output() {
    let (profile, mut store, session) = transcribing(KeepAudio::Off);
    let mic = Source::Mic;
    let good = words(mic, 60, &[segment(1, mic, 10..50, SECRET)]);
    let mut output = format!("{good:?}");
    store.commit_transcript(&session, &[good]).unwrap();
    // Refused, failed by the disk, and failed by a rule of the table, which names the row.
    let again = words(mic, 60, &[segment(2, mic, 10..50, SECRET)]);
    let mut errors = vec![store.commit_transcript(&session, &[again]).unwrap_err()];
    let next = [words(mic, 90, &[segment(2, mic, 60..80, SECRET)])];
    PLAN.set(Some((0, Mode::Fail)));
    errors.push(store.commit_transcript(&session, &next).unwrap_err());
    let trigger = format!(
        "CREATE TRIGGER fail BEFORE INSERT ON segments
         BEGIN SELECT RAISE(ABORT, '{SECRET}'); END;"
    );
    store.conn.execute_batch(&trigger).unwrap();
    errors.push(store.commit_transcript(&session, &next).unwrap_err());
    for error in errors {
        output += &format!("{error} {error:?} {error:#?}");
    }
    store
        .conn
        .execute("UPDATE notes SET title = ?1", [SECRET])
        .unwrap();
    let note = newest(&store);
    assert_eq!(texts(&note.transcripts[0]), [SECRET]);
    output += &format!("{note:?} {note:#?} {:?}", store.notes().unwrap());
    store.conn.execute_batch("DROP TRIGGER fail;").unwrap();
    drop(store);
    let recovery = Store::open(profile.path()).unwrap().take_recovery();
    output += &format!("{recovery:?}");
    for word in SECRET.split(' ').filter(|word| word.len() > 3) {
        assert!(!output.contains(word), "{word}");
    }
}
