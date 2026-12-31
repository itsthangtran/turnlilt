//! Meetings with words, from an engine that says exactly what the test tells it.

use super::super::recorder::{ENGINE_REST, Work};
use super::super::words::Words;
use super::*;
use crate::notes::{self, SessionState};
use crate::session::{Cutoff, Effect, EndReason, SWITCH_SPEECH_DEADLINE};
use crate::speech::{
    SHORT_LOSS, SPEECH_DEADLINE, Speech, SpeechAnswer, SpeechEvent, SpeechGap, SpeechSink,
    SpeechState,
};
use crate::transcript::{GapReason, TranscriptView};

const MIC: Source = Source::Microphone;
const SYSTEM: Source = Source::SystemAudio;

/// What the core gave to the engine for one session.
pub(super) struct Heard {
    generation: Generation,
    sink: Option<SpeechSink>,
    /// Source, first frame, frames and how much was lost before them.
    fed: Vec<(Source, u64, u64, Duration)>,
    /// Inputs that ended while the meeting went on.
    ended: Vec<Cutoff>,
    pub(super) stop: Option<(Vec<Cutoff>, Duration)>,
}

#[derive(Default)]
pub(super) struct Engine {
    sessions: Mutex<Vec<Heard>>,
    /// Has something left to do at Stop. Otherwise it answers every stop at once.
    busy: AtomicBool,
    /// The answers that `prepare` still waits for, how often it was called, and `release`.
    waiting: Mutex<Vec<SpeechAnswer>>,
    prepares: AtomicUsize,
    releases: AtomicUsize,
}

impl Heard {
    /// Whether it got the audio that the event is about.
    fn knows(&self, event: &SpeechEvent) -> bool {
        let (about, through) = match *event {
            SpeechEvent::Opened {
                source,
                start_frame,
                ..
            } => (source, start_frame),
            SpeechEvent::Revised {
                source, end_frame, ..
            }
            | SpeechEvent::Gap {
                source, end_frame, ..
            } => (source, end_frame),
            // `Heard` is not checked: `stop` says it on the thread that then feeds the rest, and the
            // core reads it only after that.
            SpeechEvent::Heard { .. } | SpeechEvent::Engine { .. } | SpeechEvent::Ended { .. } => {
                return true;
            }
        };
        self.got(about, through)
    }

    fn got(&self, source: Source, through: u64) -> bool {
        let mut fed = self.fed.iter().filter(|fed| fed.0 == source);
        through == 0 || fed.any(|(_, frame, frames, _)| frame + frames >= through)
    }
}

impl Engine {
    /// Waits until the session has begun and is `ready`. The state says that a meeting records before
    /// the engine is told, and a real engine never speaks about what it was not given.
    #[track_caller]
    fn once<T>(
        &self,
        generation: Generation,
        ready: impl Fn(&Heard) -> bool,
        look: impl FnOnce(&mut Heard) -> T,
    ) -> T {
        let limit = Instant::now() + PATIENCE;
        loop {
            let mut sessions = lock(&self.sessions);
            let session = sessions.iter_mut().find(|s| s.generation == generation);
            let begun = session.is_some();
            if let Some(session) = session.filter(|session| ready(session)) {
                return look(session);
            }
            drop(sessions);
            assert!(
                Instant::now() < limit,
                "the engine never got what it speaks about; begun: {begun}"
            );
            thread::sleep(MS);
        }
    }

    #[track_caller]
    pub(super) fn with<T>(&self, generation: Generation, look: impl FnOnce(&mut Heard) -> T) -> T {
        self.once(generation, |_| true, look)
    }

    #[track_caller]
    fn say(&self, generation: u64, event: SpeechEvent) {
        let about = event.clone();
        let ready = |heard: &Heard| heard.knows(&about);
        self.once(Generation(generation), ready, |heard| {
            heard.sink.as_ref().expect("listening")(event);
        });
    }

    pub(super) fn open(&self, generation: u64, source: Source, segment: u32, start_frame: u64) {
        let event = SpeechEvent::Opened {
            source,
            segment,
            start_frame,
        };
        self.say(generation, event);
    }

    /// The text of a segment up to a frame. A final one also moves the end of what was judged.
    pub(super) fn text(
        &self,
        generation: u64,
        (source, segment, revision): (Source, u32, u32),
        end_frame: u64,
        text: &str,
        is_final: bool,
    ) {
        let event = SpeechEvent::Revised {
            source,
            segment,
            revision,
            end_frame,
            text: text.into(),
            language: Some("vi".into()),
            is_final,
            at_pause: false,
        };
        self.say(generation, event);
        if is_final {
            self.heard(generation, source, end_frame);
        }
    }

    fn heard(&self, generation: u64, source: Source, through_frame: u64) {
        let event = SpeechEvent::Heard {
            source,
            through_frame,
        };
        self.say(generation, event);
    }

    /// Finishes a stopped session: everything up to its cutoffs was judged.
    pub(super) fn finish(&self, generation: u64) {
        let stop = self.with(Generation(generation), |heard| heard.stop.clone());
        for cutoff in stop.expect("stopped").0 {
            self.heard(generation, cutoff.source, cutoff.frames);
        }
        self.say(generation, SpeechEvent::Ended { complete: true });
    }
}

impl Speech for Engine {
    fn prepare(&self, answer: SpeechAnswer) {
        if self.busy.load(Ordering::SeqCst) {
            lock(&self.waiting).push(answer);
        } else {
            answer(true);
        }
        // Last, because a test that sees the call may answer it at once.
        self.prepares.fetch_add(1, Ordering::SeqCst);
    }

    fn release(&self) {
        self.releases.fetch_add(1, Ordering::SeqCst);
    }

    fn begin(
        &self,
        generation: Generation,
        _: &[(Source, u32)],
        _: Option<&str>,
        sink: SpeechSink,
    ) {
        lock(&self.sessions).push(Heard {
            generation,
            sink: Some(sink),
            fed: Vec::new(),
            ended: Vec::new(),
            stop: None,
        });
    }

    fn feed(
        &self,
        generation: Generation,
        source: Source,
        frame: u64,
        lost: Duration,
        audio: &[f32],
    ) {
        let fed = (source, frame, audio.len() as u64, lost);
        self.with(generation, |heard| heard.fed.push(fed));
    }

    fn end_input(&self, generation: Generation, cutoff: Cutoff) {
        self.with(generation, |heard| heard.ended.push(cutoff));
    }

    fn stop(&self, generation: Generation, cutoffs: &[Cutoff], within: Duration) {
        let stop = Some((cutoffs.to_vec(), within));
        self.with(generation, |heard| heard.stop = stop);
        if !self.busy.load(Ordering::SeqCst) {
            self.finish(generation.0);
        }
    }
}

impl Engine {
    /// Answers the oldest `prepare`.
    fn answer(&self, works: bool) {
        let answer = lock(&self.waiting).remove(0);
        answer(works);
    }

    /// How often it was told to load, and to give the memory back.
    fn calls(&self) -> (usize, usize) {
        let calls = [&self.prepares, &self.releases].map(|calls| calls.load(Ordering::SeqCst));
        (calls[0], calls[1])
    }
}

pub(super) fn listening(profile: &TempDir) -> (Rig, Arc<Engine>) {
    let engine = Arc::new(Engine::default());
    engine.busy.store(true, Ordering::SeqCst);
    let rig = Rig::open_with(profile.path(), Some(Arc::clone(&engine)));
    (rig, engine)
}

/// The text of every segment with its ID and whether it is final.
fn texts(view: &TranscriptView) -> Vec<(u64, String, bool)> {
    let segments = view.segments.iter();
    segments
        .map(|s| (s.id.0, s.text.as_str().to_owned(), s.is_final))
        .collect()
}

fn shown(state: &State) -> Vec<(u64, String, bool)> {
    state.transcript.as_deref().map_or_else(Vec::new, texts)
}

/// The note of the outcome: how its last session ended, and its words.
fn reopened(rig: &Rig) -> (SessionState, Vec<(u64, String, bool)>) {
    let state = rig.core.state();
    let note = state.meeting.outcome.as_ref().unwrap().saved.note;
    let note: notes::Note = rig.core.note(&note).unwrap();
    let last = note.summary.sessions.last().unwrap();
    (last.state, texts(note.transcripts.last().unwrap()))
}

#[test]
fn words_show_while_they_are_spoken_and_reopen_as_the_same_segments() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    let state = rig.record(Inputs::Both);
    rig.until("words can come", |s| s.transcript.is_some());
    assert!(state.meeting.outcome.is_none());
    rig.play(&BOTH, 2 * SECOND);
    engine.open(1, MIC, 1, RATE / 2);
    engine.text(1, (MIC, 1, 1), RATE, "chào", false);
    let partial = [(1, "chào".to_owned(), false)];
    let state = rig.after(SECOND, "shown", |s| shown(s) == partial);
    let segment = &state.transcript.as_ref().unwrap().segments[0];
    assert_eq!(segment.start_frame, RATE / 2);
    assert_close(
        Duration::from_nanos(segment.start_ns.cast_unsigned()),
        SECOND / 2,
    );
    // Words are user text, and the state may be logged.
    assert!(!format!("{state:?}").contains("chào"));

    engine.text(1, (MIC, 1, 2), 3 * RATE / 2, "chào bạn", true);
    engine.open(1, SYSTEM, 1, RATE);
    let live = [
        (1, "chào bạn".to_owned(), true),
        (2, "hello".to_owned(), true),
    ];
    engine.text(1, (SYSTEM, 1, 1), 2 * RATE, "hello", true);
    let first = rig.after(SECOND, "both", |s| shown(s) == live);
    // Stored before Stop, so that a crash keeps them.
    rig.after(SECOND, "stored", |_| {
        rig.core.notes().is_ok_and(|notes| {
            let note = rig.core.note(&notes[0].id).unwrap();
            texts(&note.transcripts[0]) == live
        })
    });
    let revision = first.transcript.as_ref().unwrap().revision;
    engine.open(1, MIC, 2, 3 * RATE / 2);
    engine.text(1, (MIC, 2, 1), 2 * RATE, "tiếp", false);
    let next = rig.after(SECOND, "newer", |s| shown(s).len() == 3);
    assert!(next.transcript.as_ref().unwrap().revision > revision);

    rig.core.stop_meeting();
    rig.wait("stopped", || {
        engine.with(Generation(1), |h| h.stop.is_some())
    });
    engine.text(1, (MIC, 2, 2), 2 * RATE, "tiếp theo", true);
    engine.finish(1);
    assert_eq!(rig.finished().0, OutcomeKind::Saved);
    assert_eq!(rig.core.state().transcript, None, "it belongs to the note");
    let mut all = live.to_vec();
    all.push((3, "tiếp theo".to_owned(), true));
    all.sort_by_key(|(id, ..)| [0, 0, 1, 2][*id as usize]);
    let (state, mut words) = reopened(&rig);
    words.sort_by_key(|(id, ..)| [0, 0, 1, 2][*id as usize]);
    assert_eq!((state, words), (SessionState::Saved, all));
}

#[test]
fn an_engine_that_has_caught_up_adds_no_wait() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    engine.busy.store(false, Ordering::SeqCst);
    rig.record(Inputs::Both);
    rig.play(&BOTH, SECOND);
    // The clock stands still from here.
    assert_eq!(rig.stop().0, OutcomeKind::Saved);
    let stop = engine.with(Generation(1), |heard| heard.stop.clone());
    let frames = RATE;
    let cutoffs = BOTH.map(|source| Cutoff { source, frames });
    assert_eq!(stop, Some((cutoffs.to_vec(), SPEECH_DEADLINE)));
    // It got every accepted frame once and in order.
    engine.with(Generation(1), |heard| {
        for source in BOTH {
            let mut next = 0;
            for (_, frame, frames, _) in heard.fed.iter().filter(|fed| fed.0 == source) {
                assert_eq!(*frame, next);
                next += frames;
            }
            assert_eq!(next, RATE);
        }
    });
}

#[test]
fn quit_waits_for_the_last_words_and_stores_them() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    rig.record(Inputs::Microphone);
    rig.play(&[MIC], SECOND);
    engine.open(1, MIC, 1, 0);
    rig.core.quit();
    rig.wait("stopped", || {
        engine.with(Generation(1), |h| h.stop.is_some())
    });
    rig.wait("committed", || {
        lock(&rig.core.store).committed(MIC.into()) == RATE
    });
    rig.advance(DRAIN_DEADLINE + SECOND);
    rig.core.quit();
    // Long enough for the threads to act on the deadline.
    thread::sleep(100 * MS);
    let state = rig.core.state();
    assert_eq!(state.meeting.phase, Phase::Stopping);
    assert!(!state.may_exit);
    engine.text(1, (MIC, 1, 1), RATE, "tạm biệt", true);
    engine.finish(1);
    rig.until("may exit", |s| s.may_exit);
    assert_eq!(rig.finished().0, OutcomeKind::Saved);
    let words = vec![(1, "tạm biệt".to_owned(), true)];
    assert_eq!(reopened(&rig), (SessionState::Saved, words));
}

#[test]
fn an_engine_that_never_ends_leaves_a_meeting_without_its_last_words() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    rig.keep_audio();
    rig.record(Inputs::Microphone);
    rig.play(&[MIC], 2 * SECOND);
    engine.open(1, MIC, 1, 0);
    engine.text(1, (MIC, 1, 1), RATE, "một", true);
    engine.open(1, MIC, 2, RATE);
    engine.text(1, (MIC, 2, 1), 2 * RATE, "hai", false);
    rig.core.stop_meeting();
    // Only then the deadline runs.
    rig.wait("stopped", || {
        engine.with(Generation(1), |h| h.stop.is_some())
    });
    rig.wait("committed", || {
        lock(&rig.core.store).committed(MIC.into()) == 2 * RATE
    });
    rig.advance(SPEECH_DEADLINE);
    let (kind, length) = rig.finished();
    assert_eq!(kind, OutcomeKind::WordsMissing);
    assert_close(length, 2 * SECOND);
    let outcome = rig.core.state().meeting.outcome.clone().unwrap();
    assert_eq!(outcome.audio, notes::KeptAudio::Kept);
    // Too late for this meeting.
    engine.text(1, (MIC, 2, 2), 2 * RATE, "hai ba", true);
    engine.finish(1);
    let first = vec![(1, "một".to_owned(), true)];
    let expected = (SessionState::WordsMissing, first);
    assert_eq!(reopened(&rig), expected);
    let note = rig.core.notes().unwrap().remove(0).id;
    drop(rig);

    let rig = Rig::open(&profile);
    assert!(rig.core.state().recovered.is_empty());
    let note = rig.core.note(&note).unwrap();
    assert_eq!(note.summary.sessions[0].state, SessionState::WordsMissing);
    let gaps = note.transcripts[0].gaps.iter().map(|gap| gap.reason);
    assert_eq!(gaps.collect::<Vec<_>>(), [GapReason::Incomplete]);
}

#[test]
fn a_switch_gives_the_last_words_less_time_and_keeps_the_meetings_apart() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    rig.record(Inputs::Microphone);
    rig.play(&[MIC], SECOND);
    engine.open(1, MIC, 1, 0);
    engine.text(1, (MIC, 1, 1), RATE / 2, "cũ", true);
    engine.open(1, MIC, 2, RATE / 2);
    engine.text(1, (MIC, 2, 1), RATE, "muộn", false);
    let destination = Destination {
        kind: SwitchKind::Meeting,
        setup: setup("Design Review", Inputs::Microphone),
    };
    rig.core.switch_meeting(Generation(1), destination);
    rig.wait("stopped", || {
        engine.with(Generation(1), |h| h.stop.is_some())
    });
    let within = engine.with(Generation(1), |heard| heard.stop.clone().unwrap().1);
    assert_eq!(within, SWITCH_SPEECH_DEADLINE);
    rig.wait("committed", || {
        lock(&rig.core.store).committed(MIC.into()) == RATE
    });
    rig.advance(SWITCH_SPEECH_DEADLINE);
    let second =
        |s: &State| s.meeting.generation == Generation(2) && s.meeting.phase == Phase::Recording;
    rig.until("switched", second);
    rig.until("words can come", |s| s.transcript.is_some());
    engine.text(1, (MIC, 2, 2), RATE, "muộn rồi", true);
    engine.open(1, MIC, 3, RATE / 2);
    engine.text(1, (MIC, 3, 1), RATE, "quá muộn", true);
    engine.finish(1);
    rig.play(&[MIC], SECOND);
    engine.open(2, MIC, 1, 0);
    engine.text(2, (MIC, 1, 1), RATE, "mới", true);
    let new = [(1, "mới".to_owned(), true)];
    rig.after(SECOND, "only new words", |s| shown(s) == new);
    engine.busy.store(false, Ordering::SeqCst);
    assert_eq!(rig.stop().0, OutcomeKind::Saved);
    drop(rig);
    let sessions = "SELECT state || end_reason FROM sessions ORDER BY rowid";
    let expected = ["words_missingswitched", "savedstopped"];
    assert_eq!(stored::<String>(&profile, sessions), expected);
    let words = "SELECT text FROM segments ORDER BY rowid";
    assert_eq!(stored::<String>(&profile, words), ["cũ", "mới"]);
}

#[test]
fn an_engine_that_ended_too_early_is_told_at_stop_without_a_wait() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    rig.keep_audio();
    rig.record(Inputs::Microphone);
    rig.play(&[MIC], SECOND);
    engine.say(1, SpeechEvent::Ended { complete: false });
    rig.play(&[MIC], SECOND);
    assert_eq!(rig.core.state().meeting.phase, Phase::Recording);
    let (kind, length) = rig.stop();
    assert_eq!(kind, OutcomeKind::WordsMissing);
    assert_close(length, 2 * SECOND);
}

#[test]
fn a_failed_write_of_words_ends_the_recording_and_later_words_do_not_hide_it() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    rig.record(Inputs::Microphone);
    rig.play(&[MIC], SECOND);
    rig.commit(&[MIC]);
    lock(&rig.core.store).fail_writes(true);
    engine.open(1, MIC, 1, 0);
    engine.text(1, (MIC, 1, 1), RATE / 2, "mất", true);
    rig.after(SECOND, "stopping", |s| s.meeting.phase != Phase::Recording);
    // Neither audio nor words were kept, and the next launch must agree.
    assert_eq!(rig.finished().0, OutcomeKind::NotSaved);
    // Nobody waits for the engine, but it must not go on.
    let within = engine.with(Generation(1), |heard| heard.stop.clone().unwrap().1);
    assert_eq!(within, Duration::ZERO);
    lock(&rig.core.store).fail_writes(false);
    drop(rig);
    let recovered = &Rig::open(&profile).core.state().recovered;
    assert_eq!(recovered.len(), 1);
    assert_eq!(recovered[0].kind, OutcomeKind::NotSaved);
}

#[test]
fn a_failed_write_after_stored_words_leaves_an_incomplete_meeting() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    rig.record(Inputs::Microphone);
    rig.play(&[MIC], SECOND);
    engine.open(1, MIC, 1, 0);
    engine.text(1, (MIC, 1, 1), RATE, "một", true);
    rig.after(SECOND, "stored", |_| {
        rig.core.notes().is_ok_and(|notes| {
            let note = rig.core.note(&notes[0].id).unwrap();
            !note.transcripts[0].segments.is_empty()
        })
    });
    lock(&rig.core.store).fail_writes(true);
    rig.play(&[MIC], SECOND);
    rig.after(SECOND, "stopping", |s| s.meeting.phase != Phase::Recording);
    // The words are there, the rest is not, and there is no audio to fall back on.
    assert_eq!(rig.finished().0, OutcomeKind::Incomplete);
    let outcome = rig.core.state().meeting.outcome.clone().unwrap();
    assert_eq!(outcome.audio, notes::KeptAudio::NotKept);
    lock(&rig.core.store).fail_writes(false);
    drop(rig);
    let recovered = &Rig::open(&profile).core.state().recovered;
    assert_eq!(recovered.len(), 1);
    assert_eq!(recovered[0].kind, OutcomeKind::Incomplete);
}

#[test]
fn words_after_a_part_that_was_never_stored_are_left_out() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    rig.keep_audio();
    rig.record(Inputs::Both);
    rig.play(&BOTH, 2 * SECOND);
    rig.commit(&BOTH);
    let stuck = lock(&rig.core.store);
    engine.open(1, MIC, 1, 0);
    engine.text(1, (MIC, 1, 1), RATE, "một", true);
    engine.open(1, MIC, 2, RATE);
    // Once this shows a second later, the commit with the first words has gone to the store. There
    // it waits for the disk, until no commit may begin.
    rig.advance(SECOND);
    engine.text(1, (MIC, 2, 1), 2 * RATE, "ha", false);
    rig.after(SECOND, "shown", |s| shown(s).len() == 2);
    rig.play(&[SYSTEM], 2 * SECOND);
    engine.text(1, (MIC, 2, 2), 2 * RATE, "hai", true);
    rig.core.stop_meeting();
    rig.after(DRAIN_DEADLINE, "given up", |_| {
        rig.core.shared().commits_ended.load(Ordering::SeqCst) == 1
    });
    drop(stuck);
    assert_eq!(rig.finished().0, OutcomeKind::Incomplete);
    let (state, words) = reopened(&rig);
    assert_eq!((state, words), (SessionState::Recoverable, Vec::new()));
}

#[test]
fn dropped_audio_and_a_lost_input_show_as_gaps_and_the_engine_learns_them() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    rig.keep_audio();
    rig.record(Inputs::Both);
    rig.play(&BOTH, SECOND);
    rig.commit(&BOTH);
    let stuck = lock(&rig.core.store);
    rig.play(&BOTH, 20 * SECOND);
    drop(stuck);
    for source in BOTH {
        // The ring has room again once most of it is saved.
        let accepted = lock(&rig.device(source)).accepted.len() as u64;
        rig.wait("saved", || {
            lock(&rig.core.store).committed(source.into()) + RATE > accepted
        });
    }
    rig.play(&BOTH, SECOND);
    rig.after(SECOND, "a gap shows", |s| {
        let view = s.transcript.as_deref();
        view.is_some_and(|v| v.gaps.iter().any(|g| g.reason == GapReason::AudioLost))
    });
    (lock(&rig.device(MIC)).report)(InputEvent::Ended(EndCause::DeviceGone));
    let state = rig.after(SECOND, "the lost input shows", |s| {
        let view = s.transcript.as_deref();
        view.is_some_and(|v| v.gaps.iter().any(|g| g.reason == GapReason::InputLost))
    });
    assert_eq!(state.meeting.phase, Phase::Recording);
    let accepted = lock(&rig.device(MIC)).accepted.len() as u64;
    engine.with(Generation(1), |heard| {
        let lost = Cutoff {
            source: MIC,
            frames: accepted,
        };
        assert_eq!(heard.ended, [lost]);
        assert!(heard.fed.iter().any(|(.., lost)| *lost > SECOND));
    });
    engine.busy.store(false, Ordering::SeqCst);
    assert_eq!(rig.stop().0, OutcomeKind::Saved);
}

#[test]
fn a_meeting_without_an_engine_never_looks_transcribed() {
    let end = |keeps_audio: bool| {
        let profile = TempDir::new().unwrap();
        let rig = Rig::open_with(profile.path(), None);
        let speech = rig.core.state().speech;
        assert_eq!(speech, SpeechState::NotWorking, "known before Start");
        if keeps_audio {
            rig.keep_audio();
        }
        rig.record(Inputs::Microphone);
        let state = rig.until("told", |s| s.transcript.is_some());
        let gap = state.transcript.as_ref().unwrap().gaps[0];
        assert_eq!((gap.reason, gap.end), (GapReason::NoEngine, None));
        rig.play(&[MIC], 2 * SECOND);
        // The clock stands still: nobody waits for words.
        let (kind, length) = rig.stop();
        let state = rig.core.state();
        let note = state.meeting.outcome.as_ref().unwrap().saved.note;
        let note = rig.core.note(&note).unwrap();
        let gaps = note.transcripts[0].gaps.iter();
        let gaps: Vec<_> = gaps.map(|g| (g.reason, g.end.map(|e| e.0))).collect();
        assert_eq!(gaps, [(GapReason::NoEngine, Some(2 * RATE))]);
        (kind, length, note.summary.sessions[0].state)
    };
    let (kind, length, state) = end(false);
    assert_eq!(kind, OutcomeKind::NothingTranscribed);
    assert_eq!(state, SessionState::NothingTranscribed);
    assert_eq!(length, Duration::ZERO);
    let (kind, length, state) = end(true);
    // The words are missing, also with the audio.
    let missing = (OutcomeKind::WordsMissing, SessionState::WordsMissing);
    assert_eq!((kind, state), missing);
    assert_close(length, 2 * SECOND);
}

#[test]
fn the_outcome_names_the_source_whose_audio_file_is_gone() {
    // The final save may fail, and then nothing else has looked at the files.
    for fails in [false, true] {
        let profile = TempDir::new().unwrap();
        let (rig, engine) = listening(&profile);
        engine.busy.store(false, Ordering::SeqCst);
        rig.keep_audio();
        rig.record(Inputs::Both);
        rig.play(&BOTH, 2 * SECOND);
        rig.wait("committed", || {
            rig.advance(SECOND);
            lock(&rig.core.store).committed(SYSTEM.into()) == 2 * RATE
        });
        let folder = profile.path().join("media");
        let files = fs::read_dir(folder).unwrap().map(|f| f.unwrap().path());
        let system = files.filter(|path| path.to_string_lossy().contains("system"));
        let system: Vec<_> = system.collect();
        assert_eq!(system.len(), 1);
        fs::remove_file(&system[0]).unwrap();
        lock(&rig.core.store).fail_writes(fails);
        let kind = rig.stop().0;
        assert_eq!(kind == OutcomeKind::Incomplete, fails);
        let outcome = rig.core.state().meeting.outcome.clone().unwrap();
        let partly = notes::KeptAudio::Partly { missing: SYSTEM };
        assert_eq!(outcome.audio, partly);
        if !fails {
            let note = rig.core.note(&outcome.saved.note).unwrap();
            assert_eq!(note.summary.sessions[0].audio, partly);
        }
    }
}

#[test]
fn a_crash_keeps_the_words_that_were_stored() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    rig.record(Inputs::Microphone);
    rig.play(&[MIC], 2 * SECOND);
    engine.open(1, MIC, 1, 0);
    engine.text(1, (MIC, 1, 1), RATE, "một", true);
    engine.open(1, MIC, 2, RATE);
    engine.text(1, (MIC, 2, 1), 2 * RATE, "hai", false);
    let words = |rig: &Rig| {
        texts(
            &rig.core
                .note(&rig.core.notes().unwrap()[0].id)
                .unwrap()
                .transcripts[0],
        )
    };
    rig.after(SECOND, "stored", |_| words(&rig).len() == 1);
    // Stands for the end of the process: nothing after this reaches the disk.
    lock(&rig.core.store).fail_writes(true);
    drop(rig);
    let rig = Rig::open(&profile);
    assert_eq!(rig.core.state().recovered[0].kind, OutcomeKind::Incomplete);
    assert_eq!(words(&rig), [(1, "một".to_owned(), true)]);
}

#[test]
fn words_after_the_deadline_do_not_count() {
    let mut words = Words::begin(None, Generation(1), &[(MIC, 48_000)], &[], Box::new(|_| {}));
    words.close();
    words.hear(SpeechEvent::Opened {
        source: MIC,
        segment: 1,
        start_frame: 0,
    });
    words.hear(SpeechEvent::Revised {
        source: MIC,
        segment: 1,
        revision: 1,
        end_frame: RATE,
        text: "muộn".into(),
        language: None,
        is_final: true,
        at_pause: false,
    });
    assert!(words.show(0, 0).expect("a first view").segments.is_empty());
}

#[test]
fn a_client_learns_that_the_speaker_had_paused() {
    for at_pause in [true, false] {
        let mut words = Words::begin(None, Generation(1), &[(MIC, 48_000)], &[], Box::new(|_| {}));
        words.hear(SpeechEvent::Opened {
            source: MIC,
            segment: 1,
            start_frame: 0,
        });
        words.hear(SpeechEvent::Revised {
            source: MIC,
            segment: 1,
            revision: 1,
            end_frame: RATE,
            text: "xong rồi".into(),
            language: None,
            is_final: false,
            at_pause,
        });
        let view = words.show(0, 0).expect("a first view");
        assert_eq!(view.segments[0].at_pause, at_pause);
    }
}

#[test]
fn only_a_switch_shortens_the_wait_for_words() {
    for reason in [EndReason::Stopped, EndReason::Quit, EndReason::Slept] {
        assert_eq!(reason.speech_deadline(), Duration::from_secs(10));
    }
    let switched = EndReason::Switched.speech_deadline();
    assert_eq!(switched, Duration::from_secs(5));
}

#[test]
fn the_engine_loads_for_an_offered_meeting_and_rests_without_one() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    assert_eq!(rig.core.state().speech, SpeechState::Loading);
    rig.core.meeting_offered();
    rig.wait("told to load", || engine.calls() == (1, 0));
    engine.answer(true);
    rig.until("ready", |s| s.speech == SpeechState::Ready);
    // It stays loaded for a while, so that opening and closing a menu does not load it again.
    for _ in 0..3 {
        rig.core.offer_ended();
        rig.core.meeting_offered();
    }
    rig.core.offer_ended();
    thread::sleep(20 * MS);
    rig.advance(ENGINE_REST - SECOND);
    thread::sleep(20 * MS);
    assert_eq!(engine.calls(), (1, 0));
    rig.advance(SECOND);
    rig.wait("told to rest", || engine.calls() == (1, 1));

    // Offered again: the old answer comes late and says nothing about this one.
    rig.core.meeting_offered();
    rig.wait("told to load", || engine.calls() == (2, 1));
    rig.until("loading", |s| s.speech == SpeechState::Loading);
    rig.core.offer_ended();
    thread::sleep(20 * MS);
    rig.advance(ENGINE_REST);
    rig.wait("told to rest", || engine.calls() == (2, 2));
    rig.core.meeting_offered();
    rig.wait("told to load", || engine.calls() == (3, 2));
    engine.answer(false);
    thread::sleep(20 * MS);
    assert_eq!(rig.core.state().speech, SpeechState::Loading);
    engine.answer(false);
    rig.until("not working", |s| s.speech == SpeechState::NotWorking);

    // The next offer asks again, because it may work now.
    rig.core.meeting_offered();
    rig.wait("told to load", || engine.calls() == (4, 2));
    engine.answer(false);
    rig.until("not working", |s| s.speech == SpeechState::NotWorking);

    // Start asks again too. The end of the offer right before changes nothing.
    rig.core.offer_ended();
    thread::sleep(20 * MS);
    rig.record(Inputs::Microphone);
    rig.advance(ENGINE_REST);
    thread::sleep(20 * MS);
    assert_eq!(engine.calls(), (5, 2));
    rig.until("loading", |s| s.speech == SpeechState::Loading);
    engine.answer(true);
    rig.until("ready", |s| s.speech == SpeechState::Ready);
    engine.busy.store(false, Ordering::SeqCst);
    rig.core.meeting_offered();
    rig.stop();
    // The worker rests after a session, and the next meeting is still offered.
    rig.wait("told to load", || engine.calls() == (6, 2));
}

#[test]
fn a_start_loads_the_engine_and_an_attempt_that_never_records_lets_it_rest() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    let check = Some(Err(InputProblem::Denied));
    rig.script(MIC, Script { check, ..WORKS });
    rig.core
        .start_meeting(setup("Weekly Sync", Inputs::Microphone));
    rig.until("blocked", |s| s.meeting.problem.is_some());
    thread::sleep(20 * MS);
    rig.advance(ENGINE_REST);
    rig.wait("told to rest", || engine.calls() == (1, 1));
}

#[test]
fn only_the_running_session_says_whether_the_engine_works() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    engine.busy.store(false, Ordering::SeqCst);
    rig.record(Inputs::Microphone);
    rig.until("ready", |s| s.speech == SpeechState::Ready);
    let engine_works = |session, works| engine.say(session, SpeechEvent::Engine { works });
    engine_works(1, false);
    rig.until("not working", |s| s.speech == SpeechState::NotWorking);
    engine_works(1, true);
    rig.until("ready", |s| s.speech == SpeechState::Ready);
    rig.play(&[MIC], SECOND);
    rig.stop();
    rig.record(Inputs::Microphone);
    engine_works(1, false);
    thread::sleep(20 * MS);
    assert_eq!(rig.core.state().speech, SpeechState::Ready);
}

#[test]
fn words_that_come_after_the_speech_deadline_are_not_stored() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    rig.keep_audio();
    rig.record(Inputs::Microphone);
    rig.play(&[MIC], 2 * SECOND);
    engine.open(1, MIC, 1, 0);
    engine.text(1, (MIC, 1, 1), RATE, "một", true);
    rig.commit(&[MIC]);
    // In a run, the end of the words and the final save follow each other so closely that an engine
    // can only sometimes get in between.
    let generation = Generation(1);
    let end = Work::Effect(Effect::EndWords { generation });
    rig.core.shared().work.send(end).unwrap();
    engine.open(1, MIC, 2, RATE);
    engine.text(1, (MIC, 2, 1), 2 * RATE, "muộn", true);
    rig.core.stop_meeting();
    rig.after(SPEECH_DEADLINE, "finished", |s| s.meeting.outcome.is_some());
    let first = vec![(1, "một".to_owned(), true)];
    assert_eq!(reopened(&rig), (SessionState::WordsMissing, first));
}

#[test]
fn live_words_show_at_most_four_times_a_second() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    rig.record(Inputs::Microphone);
    rig.until("a first view", |s| s.transcript.is_some());
    // Something to speak about, in less time than the next view takes.
    rig.play(&[MIC], 100 * MS);
    engine.open(1, MIC, 1, 0);
    engine.text(1, (MIC, 1, 1), 100, "a", false);
    rig.advance(SECOND);
    rig.until("a", |s| shown(s) == [(1, "a".to_owned(), false)]);
    engine.text(1, (MIC, 1, 2), 200, "b", false);
    rig.advance(249 * MS);
    thread::sleep(100 * MS);
    assert_eq!(shown(&rig.core.state()), [(1, "a".to_owned(), false)]);
    rig.advance(MS);
    rig.until("b", |s| shown(s) == [(1, "b".to_owned(), false)]);
}

#[test]
fn a_short_loss_keeps_its_gap_and_a_segment_can_span_it() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    rig.keep_audio();
    rig.record(Inputs::Microphone);
    rig.play(&[MIC], SECOND);
    // One buffer is lost.
    lock(&rig.device(MIC)).next += RATE * 14 / 1000;
    rig.advance(14 * MS);
    rig.play(&[MIC], SECOND);
    engine.open(1, MIC, 1, 0);
    engine.text(1, (MIC, 1, 1), 2 * RATE, "một câu", true);
    engine.busy.store(false, Ordering::SeqCst);
    assert_eq!(rig.stop().0, OutcomeKind::Saved);
    let lost = engine.with(Generation(1), |heard| {
        let lost = heard.fed.iter().filter(|fed| !fed.3.is_zero());
        lost.map(|fed| (fed.1, fed.3)).collect::<Vec<_>>()
    });
    let [(frame, lost)] = lost[..] else {
        panic!("{lost:?}")
    };
    assert_eq!(frame, RATE);
    assert_close(lost, 14 * MS);
    let outcome = rig.core.state().meeting.outcome.clone().unwrap();
    assert_close(outcome.missing[0].length, 14 * MS);
    let note = rig.core.note(&outcome.saved.note).unwrap();
    let view = &note.transcripts[0];
    let [gap] = view.gaps[..] else {
        panic!("{view:?}")
    };
    assert_eq!((gap.reason, gap.start_frame), (GapReason::AudioLost, RATE));
    let segment = &view.segments[0];
    let length = Duration::from_nanos((segment.end_ns - segment.start_ns).cast_unsigned());
    assert_close(length, 2 * SECOND + 14 * MS);
    drop(rig);
    // The kept file has what was accepted, without the silence.
    assert_eq!(kept(&profile, "mic").len() as u64, 2 * RATE);
}

#[test]
fn lost_audio_inside_an_outage_does_not_count_as_missing_words() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    rig.keep_audio();
    rig.record(Inputs::Microphone);
    let ms = RATE / 1000;
    rig.play(&[MIC], SECOND);
    lock(&rig.device(MIC)).next += 80 * ms;
    rig.advance(80 * MS);
    rig.play(&[MIC], SECOND);
    // Less than a second of words, but more than a second passed.
    let (from, to) = (RATE - 480 * ms, RATE + 464 * ms);
    engine.open(1, MIC, 1, 0);
    engine.text(1, (MIC, 1, 1), from, "một câu", true);
    engine.say(
        1,
        SpeechEvent::Gap {
            source: MIC,
            start_frame: from,
            end_frame: to,
            reason: SpeechGap::EngineFailed,
        },
    );
    engine.open(1, MIC, 2, to);
    engine.text(1, (MIC, 2, 1), 2 * RATE, "câu sau", true);
    engine.busy.store(false, Ordering::SeqCst);
    assert_eq!(rig.stop().0, OutcomeKind::Saved);
    let note = rig.core.state().meeting.outcome.clone().unwrap().saved.note;
    let view = &rig.core.note(&note).unwrap().transcripts[0];
    let words = view.gaps.iter().filter(|gap| gap.reason.is_speech());
    let lengths: Vec<_> = words
        .map(|gap| (gap.end.unwrap().1 - gap.start_ns) / 1_000_000)
        .collect();
    assert_eq!(lengths, [480, 464]);
}

#[test]
fn a_microphone_that_ends_before_the_user_was_told_is_one_gap() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    rig.record(Inputs::Both);
    rig.play(&BOTH, 2 * SECOND);
    let cause = EndCause::DeviceGone;
    let device = rig.device(MIC);
    (lock(&device).report)(InputEvent::Away { cause: Some(cause) });
    (lock(&device).report)(InputEvent::Ended(cause));
    rig.wait("closed", || lock(&device).closed);
    rig.play(&[SYSTEM], 3 * SECOND);
    let lost = |s: &State| {
        let gaps = s.transcript.as_deref().map_or(&[][..], |view| &view.gaps);
        let lost = gaps.iter().filter(|gap| gap.reason == GapReason::InputLost);
        lost.count()
    };
    let state = rig.after(SECOND, "the gap shows", |s| lost(s) > 0);
    assert_eq!(lost(&state), 1);
    engine.busy.store(false, Ordering::SeqCst);
    assert_eq!(rig.stop().0, OutcomeKind::Saved);
}

#[test]
fn a_microphone_that_is_away_is_one_gap_that_ends_when_it_is_back() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    rig.record(Inputs::Both);
    rig.play(&BOTH, 2 * SECOND);
    let report = |cause| (lock(&rig.device(MIC)).report)(InputEvent::Away { cause });
    let gaps = |state: &State| {
        let view = state.transcript.as_deref();
        view.map_or(Vec::new(), |view| view.gaps.clone())
    };
    report(Some(EndCause::DeviceGone));
    for played in 1..=12 {
        rig.play(&[SYSTEM], 5 * SECOND);
        // The ring has room for 10 seconds, and no other audio may be lost here.
        let got = |heard: &Heard| heard.got(SYSTEM, (2 + 5 * played) * RATE);
        engine.once(Generation(1), got, |_| ());
    }
    let state = rig.after(SECOND / 4, "the open gap shows", |s| !gaps(s).is_empty());
    let shown = gaps(&state);
    let [gap] = shown[..] else {
        panic!("{shown:?}");
    };
    assert_eq!((gap.source, gap.reason), (MIC, GapReason::InputLost));
    assert_eq!((gap.start_frame, gap.end), (2 * RATE, None));
    // Its last sentence ends now and does not stay open until the microphone is back.
    engine.with(Generation(1), |heard| {
        let ends = |fed: &&(Source, u64, u64, Duration)| fed.0 == MIC && fed.2 == 0;
        let ends: Vec<_> = heard.fed.iter().filter(ends).collect();
        assert_eq!(ends, [&(MIC, 2 * RATE, 0, SHORT_LOSS)]);
        assert_eq!(heard.ended, []);
    });

    let gone = u64::try_from((60 * SECOND).as_millis()).unwrap() * RATE / 1000;
    lock(&rig.device(MIC)).next += gone;
    rig.play(&BOTH, 2 * SECOND);
    report(None);
    let state = rig.after(SECOND / 4, "the gap ends", |s| {
        gaps(s).iter().any(|gap| gap.end.is_some())
    });
    let shown = gaps(&state);
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(shown[0].reason, GapReason::InputLost);
    let (frame, end) = shown[0].end.unwrap();
    assert_eq!((frame, shown[0].start_ns), (2 * RATE, 2_000_000_000));
    assert!(end >= 62_000_000_000, "{end}");

    // Less than a second without words, but the microphone was away in between.
    let (from, to) = (2 * RATE - 480 * RATE / 1000, 2 * RATE + 464 * RATE / 1000);
    engine.open(1, MIC, 1, 0);
    engine.text(1, (MIC, 1, 1), from, "một câu", true);
    engine.say(
        1,
        SpeechEvent::Gap {
            source: MIC,
            start_frame: from,
            end_frame: to,
            reason: SpeechGap::EngineFailed,
        },
    );
    engine.busy.store(false, Ordering::SeqCst);
    assert_eq!(rig.stop().0, OutcomeKind::Saved);
    let note = rig.core.state().meeting.outcome.clone().unwrap().saved.note;
    let stored = &rig.core.note(&note).unwrap().transcripts[0];
    let lost: Vec<_> = (stored.gaps.iter())
        .filter(|gap| gap.reason == GapReason::InputLost)
        .collect();
    assert_eq!(lost, [&shown[0]]);
    let words = stored.gaps.iter().filter(|gap| gap.reason.is_speech());
    let lengths: Vec<_> = words
        .map(|gap| (gap.end.unwrap().1 - gap.start_ns) / 1_000_000)
        .collect();
    assert_eq!(lengths, [480, 464]);
}
