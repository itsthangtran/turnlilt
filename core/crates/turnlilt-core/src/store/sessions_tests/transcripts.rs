//! Words in the store: a meeting interrupted everywhere, refused requests, tails and expiry.

use super::*;
use crate::notes::{KeptAudio, Note, SessionState};
use crate::transcript::{
    Gap, GapReason, Language, Segment, SegmentId, TranscriptPart, TranscriptView,
};

const SECRET: &str = "the merger is on Friday";

/// One frame per nanosecond keeps the times easy to read.
pub(super) fn segment(
    id: u64,
    source: Source,
    frames: std::ops::Range<u64>,
    text: &str,
) -> Segment {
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
        at_pause: false,
    }
}

pub(super) fn words(source: Source, through: u64, segments: &[Segment]) -> TranscriptPart {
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
pub(super) fn hear(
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

pub(super) fn transcribing(keep_audio: KeepAudio) -> (TempDir, Store, SessionId) {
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
    let mut one_and_gap = words(mic, 60, &[segment(1, mic, 10..50, "one")]);
    one_and_gap.gaps = left_out(mic, 50..60, GapReason::QueueFull).gaps;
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
            words(mic, 60, &[segment(1, mic, 10..50, "x")]),
            "a changed text",
        ),
        (one_and_gap, "a new gap in stored audio"),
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
    use Outcome::{Failed, NothingTranscribed, Recoverable, Saved, WordsMissing};
    let mic = Source::Mic;
    let one = || segment(1, mic, 10..50, "one");
    let (off, kept) = (KeepAudio::Off, KeepAudio::Days7);
    let mut one_and_gap = left_out(mic, 50..100, EngineFailed);
    one_and_gap.segments.push(one());
    for (keep_audio, part, incomplete, expected, tail, saved_ns) in [
        // Quiet up to the cutoff is finished, and so is a stated gap if anything else was kept.
        (off, words(mic, 100, &[one()]), false, Saved, None, 100),
        (off, words(mic, 100, &[]), false, Saved, None, 100),
        (off, one_and_gap, false, Saved, None, 100),
        (
            kept,
            left_out(mic, 0..100, NoEngine),
            false,
            Saved,
            None,
            100,
        ),
        // Nobody listened, and there is no audio to listen to later.
        (
            off,
            left_out(mic, 0..100, EngineFailed),
            false,
            NothingTranscribed,
            None,
            0,
        ),
        (
            off,
            left_out(mic, 0..100, NoEngine),
            false,
            NothingTranscribed,
            None,
            0,
        ),
        // The audio is complete, so all of its length counts.
        (
            off,
            words(mic, 60, &[one()]),
            false,
            WordsMissing,
            Some(60),
            100,
        ),
        (
            kept,
            words(mic, 99, &[one()]),
            false,
            WordsMissing,
            Some(99),
            100,
        ),
        (kept, words(mic, 5, &[]), false, WordsMissing, Some(5), 100),
        // Neither audio nor a single word is left.
        (
            off,
            words(mic, 5, &[]),
            false,
            NothingTranscribed,
            Some(5),
            0,
        ),
        (off, words(mic, 5, &[]), true, Failed, Some(5), 0),
        // Something is wrong with the audio as well. What was kept of it is there without words.
        (
            kept,
            words(mic, 60, &[one()]),
            true,
            Recoverable,
            Some(60),
            100,
        ),
        (kept, words(mic, 5, &[]), true, Recoverable, Some(5), 100),
        (
            off,
            words(mic, 60, &[one()]),
            true,
            Recoverable,
            Some(60),
            50,
        ),
    ] {
        let (profile, mut store, session) = transcribing(keep_audio);
        let quiet = words(Source::System, 100, &[]);
        store.commit_transcript(&session, &[part, quiet]).unwrap();
        let cutoffs = [(mic, 100), (Source::System, 100)];
        // The caller does not know about the tail. The stored offsets do.
        let (finished, _) = store
            .finalize(&session, &end(&cutoffs), incomplete)
            .unwrap();
        assert_eq!(finished.outcome, expected);
        assert_eq!(finished.saved_ns, saved_ns);
        drop(store);
        // It stays that way after a restart.
        let mut store = Store::open(profile.path()).unwrap();
        assert_eq!(store.take_recovery(), Recovery::default());
        assert_eq!(tails(&view(&store)), [tail, None]);
        let session = newest(&store).summary.sessions.remove(0);
        let state = match expected {
            Saved => SessionState::Saved,
            Recoverable => SessionState::Recoverable,
            WordsMissing => SessionState::WordsMissing,
            NothingTranscribed => SessionState::NothingTranscribed,
            Failed => SessionState::Failed,
        };
        assert_eq!((session.state, session.saved_ns), (state, saved_ns));
        let audio = match keep_audio {
            KeepAudio::Off => KeptAudio::NotKept,
            _ => KeptAudio::Kept,
        };
        assert_eq!((finished.audio, session.audio), (audio, audio));
    }
}

#[test]
fn a_second_without_words_in_one_source_is_missing_words() {
    use Outcome::{NothingTranscribed, Recoverable, Saved, WordsMissing};
    type Gaps<'a> = &'a [(i64, i64)];
    let (off, kept) = (KeepAudio::Off, KeepAudio::Days7);
    let short: Vec<_> = (0..10).map(|i| (i * 200, i * 200 + 100)).collect();
    // Gaps of each source in milliseconds, and the outcome.
    let cases: [(Gaps, Gaps, Outcome); 11] = [
        (&[(0, 900)], &[], Saved),
        (&[(0, 1000)], &[], WordsMissing),
        (&[], &[(500, 1500)], WordsMissing),
        (&short, &[], WordsMissing),
        (&short[..9], &[], Saved),
        // Two sources are never added up.
        (&[(0, 600)], &[(600, 1200)], Saved),
        // Shared time counts once, also inside a longer gap.
        (&[(0, 600), (300, 900)], &[], Saved),
        (&[(0, 900), (100, 200), (800, 950)], &[], Saved),
        (&[(0, 700), (500, 1000)], &[], WordsMissing),
        // But it does not make the longer gap shorter, and another source takes nothing away.
        (&[(0, 1000), (100, 200)], &[], WordsMissing),
        (&[(0, 900)], &[(100, 1100)], WordsMissing),
    ];
    let run = |keep_audio, gaps: [Vec<(i64, i64)>; 2], word, incomplete, expected| {
        let (profile, mut store, session) = transcribing(keep_audio);
        let parts = [Source::Mic, Source::System].map(|source| {
            let reasons = [
                GapReason::QueueFull,
                GapReason::EngineFailed,
                GapReason::NoEngine,
            ];
            let gaps = gaps[usize::from(source == Source::System)].iter();
            TranscriptPart {
                gaps: gaps
                    .zip(reasons.into_iter().cycle())
                    .zip(0..)
                    .map(|((&(start_ns, end_ns), reason), frame)| Gap {
                        source: source.into(),
                        start_frame: frame,
                        start_ns,
                        end: Some((frame + 1, end_ns)),
                        reason,
                    })
                    .collect(),
                ..words(source, 100, &[])
            }
        });
        let [mut mic, system] = parts;
        if word {
            mic.segments.push(segment(1, Source::Mic, 50..90, "one"));
        }
        store.commit_transcript(&session, &[mic, system]).unwrap();
        let cutoffs = [(Source::Mic, 100), (Source::System, 100)];
        let (finished, _) = store
            .finalize(&session, &end(&cutoffs), incomplete)
            .unwrap();
        assert_eq!(finished.outcome, expected, "{gaps:?}");
        // A gap that is not a missing end never shortens what is saved.
        let saved_ns = if expected == NothingTranscribed {
            0
        } else {
            100
        };
        assert_eq!(finished.saved_ns, saved_ns, "{gaps:?}");
        drop(store);
        let store = Store::open(profile.path()).unwrap();
        let session = newest(&store).summary.sessions.remove(0);
        let state = match expected {
            Saved => SessionState::Saved,
            WordsMissing => SessionState::WordsMissing,
            NothingTranscribed => SessionState::NothingTranscribed,
            _ => SessionState::Recoverable,
        };
        assert_eq!((session.state, session.saved_ns), (state, saved_ns));
    };
    let nanos = |gaps: &[(i64, i64)]| gaps.iter().map(|gap| (gap.0 * MS, gap.1 * MS)).collect();
    for (mic, system, expected) in cases {
        // With kept audio it is the same without a single word.
        run(off, [nanos(mic), nanos(system)], true, false, expected);
        run(kept, [nanos(mic), nanos(system)], false, false, expected);
    }
    let second = || vec![(0, 1000 * MS)];
    run(
        kept,
        [vec![(0, 1000 * MS - 1)], Vec::new()],
        true,
        false,
        Saved,
    );
    run(
        off,
        [second(), Vec::new()],
        false,
        false,
        NothingTranscribed,
    );
    run(off, [second(), Vec::new()], true, true, Recoverable);

    // Lost audio is not missing words.
    let (_profile, mut store, session) = transcribing(off);
    let lost = Progress {
        overflows: &[Overflow {
            start_frame: 100,
            end_frame: 200,
            start_ns: 0,
            end_ns: 2000 * MS,
            cause: LossCause::Dropped,
        }],
        ..part(Source::Mic, 200, 2000, &[])
    };
    store.commit_progress(&session, &[lost]).unwrap();
    let parts = [
        words(Source::Mic, 200, &[]),
        words(Source::System, 100, &[]),
    ];
    store.commit_transcript(&session, &parts).unwrap();
    let cutoffs = [(Source::Mic, 200), (Source::System, 100)];
    let (finished, _) = store.finalize(&session, &end(&cutoffs), false).unwrap();
    assert_eq!((finished.outcome, finished.missing.len()), (Saved, 1));
}

#[test]
fn kept_audio_is_what_the_files_say() {
    use crate::session::Source as Input;
    for (gone, expected) in [
        (
            &["mic"][..],
            KeptAudio::Partly {
                missing: Input::Microphone,
            },
        ),
        (
            &["system"],
            KeptAudio::Partly {
                missing: Input::SystemAudio,
            },
        ),
        (&["mic", "system"], KeptAudio::Unavailable),
    ] {
        for crash in [false, true] {
            let (profile, mut store, session) = transcribing(KeepAudio::Days7);
            for source in gone {
                let file = format!("{}-{source}.caf", session.0);
                fs::remove_file(profile.path().join(MEDIA_DIR).join(file)).unwrap();
            }
            let finished = if crash {
                drop(store);
                store = Store::open(profile.path()).unwrap();
                store.take_recovery().sessions.remove(0)
            } else {
                let cutoffs = [(Source::Mic, 100), (Source::System, 100)];
                store.finalize(&session, &end(&cutoffs), false).unwrap().0
            };
            assert_eq!(finished.audio, expected);
            assert_eq!(newest(&store).summary.sessions[0].audio, expected);
        }
    }
}

#[test]
fn a_file_that_is_one_frame_short_is_not_kept_audio_after_a_failed_save() {
    let (profile, store, session) = transcribing(KeepAudio::Days7);
    assert_eq!(store.kept_audio(&session), KeptAudio::Kept);
    let shorten = |source: &str| {
        let name = format!("{}-{source}.caf", session.0);
        let path = profile.path().join(MEDIA_DIR).join(name);
        let file = fs::OpenOptions::new().write(true).open(path).unwrap();
        file.set_len(file.metadata().unwrap().len() - 2).unwrap();
    };
    shorten("system");
    let missing = crate::session::Source::SystemAudio;
    assert_eq!(store.kept_audio(&session), KeptAudio::Partly { missing });
    shorten("mic");
    assert_eq!(store.kept_audio(&session), KeptAudio::Unavailable);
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

    // Everything but the audio itself stays the same.
    let assert_only_audio = |store: &Store, audio| {
        let mut expected = before.clone();
        expected.summary.sessions[0].audio = audio;
        assert_eq!(newest(store), expected);
    };
    assert_only_audio(&store, KeptAudio::Kept);
    drop(store);
    let [mic, system] = ["mic", "system"].map(|source| {
        let file = format!("{}-{source}.caf", session.0);
        profile.path().join(MEDIA_DIR).join(file)
    });
    let content = fs::read(&mic).unwrap();
    fs::remove_file(&system).unwrap();
    let missing = crate::session::Source::SystemAudio;
    let partly = KeptAudio::Partly { missing };
    assert_only_audio(&Store::open(profile.path()).unwrap(), partly);
    fs::remove_file(&mic).unwrap();
    let store = Store::open(profile.path()).unwrap();
    assert_only_audio(&store, KeptAudio::Unavailable);
    drop(store);
    fs::write(&mic, content).unwrap();
    let mut store = Store::open(profile.path()).unwrap();
    assert_only_audio(&store, partly);
    let expiry = store.expire_media(T0 + 40 + 7 * DAY).unwrap();
    assert_eq!(expiry.deleted, 2);
    assert_only_audio(&store, KeptAudio::Deleted);
    drop(store);
    assert_only_audio(&Store::open(profile.path()).unwrap(), KeptAudio::Deleted);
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
