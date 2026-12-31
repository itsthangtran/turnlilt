//! The store thread: performs the store work of the sessions, one job at a time and in order.

use std::mem;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::recorder::Work;
use super::{Shared, kept_audio};
use crate::captions::WholeTranslation;
use crate::media::AudioFile;
use crate::session::{
    self, Blocker, Cutoff, EndReason, Generation, KeptAudio, MeetingSetup, MissingAudio,
    NoteChoice, OperationId, SaveResult, SavedSetup, SessionId,
};
use crate::store::{
    self, CaptureEnd, KeepAudio, Origin, Overflow, Progress, Store, UnixMillis, Waiting,
};
use crate::transcript::TranscriptPart;
use crate::{CoreError, ErrorCode, lock};

pub(super) enum Job {
    Prepare {
        operation: OperationId,
        note: NoteChoice,
        switched: bool,
        setup: MeetingSetup,
        at: SystemTime,
    },
    Discard {
        session: SessionId,
    },
    Begin {
        generation: Generation,
        session: SessionId,
        opened: Vec<(session::Source, u32)>,
        at: SystemTime,
    },
    Commit {
        generation: Generation,
        session: SessionId,
        parts: Vec<Part>,
        words: Vec<TranscriptPart>,
    },
    EndInput {
        generation: Generation,
        session: SessionId,
        cutoff: Cutoff,
        /// The frame and time from which it gave nothing.
        gap: (u64, i64),
    },
    /// Makes the user's Stop durable before the rest is committed.
    Stop {
        session: SessionId,
        end: End,
    },
    Finalize(Finalize),
    /// Stored once nothing else is left to do.
    Translations(Vec<WholeTranslation>),
    Expire,
}

/// How the capture ended.
pub(super) struct End {
    pub(super) cutoffs: Vec<Cutoff>,
    pub(super) at: SystemTime,
    pub(super) reason: EndReason,
}

impl End {
    fn cutoffs(&self) -> Vec<(store::Source, u64)> {
        let cutoffs = self.cutoffs.iter();
        cutoffs
            .map(|cutoff| (cutoff.source.into(), cutoff.frames))
            .collect()
    }

    fn stored<'a>(&self, cutoffs: &'a [(store::Source, u64)]) -> CaptureEnd<'a> {
        CaptureEnd {
            at: millis(self.at),
            reason: match self.reason {
                EndReason::Stopped => store::EndReason::Stopped,
                EndReason::Switched => store::EndReason::Switched,
                EndReason::InputsLost => store::EndReason::InputsLost,
                EndReason::WriteFailed => store::EndReason::SaveFailed,
                EndReason::Slept => store::EndReason::Slept,
                EndReason::Quit => store::EndReason::Quit,
            },
            cutoffs,
        }
    }
}

pub(super) struct Finalize {
    pub(super) operation: OperationId,
    pub(super) session: SessionId,
    pub(super) complete: bool,
    pub(super) end: End,
    /// Gaps after the last committed frames.
    pub(super) tails: Vec<Part>,
    /// The last words, up to the committed frames.
    pub(super) words: Vec<TranscriptPart>,
}

/// What one source accepted since its last commit.
pub(super) struct Part {
    pub(super) source: session::Source,
    /// Frames accepted so far, with this part.
    pub(super) frame: u64,
    /// When the last of them ended, on the session clock.
    pub(super) end_ns: i64,
    pub(super) overflows: Vec<Overflow>,
    /// Empty when the session keeps no audio.
    pub(super) samples: Vec<f32>,
}

/// What the session thread must know. It tells the coordinator.
pub(super) enum Done {
    Prepared {
        operation: OperationId,
        result: Result<(SavedSetup, KeepAudio), Blocker>,
    },
    Committed {
        generation: Generation,
        parts: Vec<Part>,
    },
    WriteFailed {
        generation: Generation,
    },
    Finalized {
        operation: OperationId,
        result: SaveResult,
        length: Duration,
        audio: KeptAudio,
        missing: Vec<MissingAudio>,
    },
}

/// What the store thread knows about the running session.
#[derive(Default)]
struct Saved {
    /// The end of the last committed audio, in case the last write fails.
    ns: Option<i64>,
    keeps_audio: bool,
    has_words: bool,
    /// Some words did not reach the store. Later ones must not follow them, because the store would
    /// then believe that it has everything up to there.
    lacks_words: bool,
}

/// Vietnamese that is not stored yet.
#[derive(Default)]
struct Late {
    /// The sessions of this run that began, oldest first.
    sessions: Vec<(Generation, store::SessionId)>,
    waiting: Vec<Waiting>,
    /// Something came that can be stored, or the words that it waits for.
    is_due: bool,
}

impl Late {
    fn add(&mut self, whole: Vec<WholeTranslation>) {
        for whole in whole {
            let mut newest_first = self.sessions.iter().rev();
            // Without a session its meeting could not even begin in the store.
            if let Some((_, session)) = newest_first.find(|it| it.0 == whole.generation) {
                self.waiting.push((session.clone(), whole));
                self.is_due = true;
            }
        }
    }

    /// A failure changes nothing for the meeting. The next words or translations try again.
    fn store(&mut self, shared: &Shared, store: &Mutex<Store>) {
        if mem::take(&mut self.is_due)
            && !self.waiting.is_empty()
            && let Ok(true) = lock(store).keep_translations(&mut self.waiting)
        {
            shared.change(|state| state.translations_revision += 1);
        }
    }
}

/// `kept` are the files behind [`super::State::kept_audio`].
pub(super) fn run(
    shared: &Arc<Shared>,
    store: &Mutex<Store>,
    jobs: &Receiver<Job>,
    mut kept: Vec<AudioFile>,
) {
    let mut saved = Saved::default();
    let mut late = Late::default();
    loop {
        let job = match jobs.try_recv() {
            Err(TryRecvError::Empty) => {
                late.store(shared, store);
                jobs.recv().ok()
            }
            next => next.ok(),
        };
        let Some(job) = job else {
            return late.store(shared, store);
        };
        // Until the answer is sent, so that whoever sees the result here can rely on the answer.
        let mut store = lock(store);
        let is_listed = matches!(
            job,
            Job::Prepare { .. }
                | Job::Discard { .. }
                | Job::Begin { .. }
                | Job::Stop { .. }
                | Job::Finalize(_)
        );
        let done = match job {
            Job::Prepare {
                operation,
                note,
                switched,
                setup,
                at,
            } => {
                let result = prepare(&mut store, note, switched, &setup, at);
                let kept = |&(_, keep_audio): &_| keep_audio != KeepAudio::Off;
                saved = Saved {
                    keeps_audio: result.as_ref().is_ok_and(kept),
                    ..Saved::default()
                };
                Some(Done::Prepared { operation, result })
            }
            Job::Discard { session } => {
                // An attempt that stays is removed at the next launch.
                let _ = store.delete_attempt(&session.into());
                None
            }
            Job::Begin {
                generation,
                session,
                opened,
                at,
            } => {
                let opened: Vec<_> = opened
                    .into_iter()
                    .map(|(source, rate)| (source.into(), rate))
                    .collect();
                let session = session.into();
                let begun = store.begin_recording(&session, &opened, true, millis(at));
                late.sessions.push((generation, session));
                failure(generation, begun)
            }
            Job::Commit {
                generation,
                session,
                parts,
                words,
            } => {
                // Read after any wait for the store, so that nothing begins after the end.
                if generation.0 <= shared.commits_ended.load(Ordering::Acquire) {
                    saved.lacks_words |= !words.is_empty();
                    None
                } else {
                    let committed = commit(&mut store, session, &parts);
                    if committed.is_ok() {
                        let ended = parts.iter().filter(|part| part.frame > 0);
                        saved.ns = saved.ns.max(ended.map(|part| part.end_ns).max());
                    }
                    let written =
                        committed.and_then(|()| commit_words(&mut store, session, &words));
                    if written.is_ok() {
                        let has_words = words.iter().any(TranscriptPart::has_words);
                        saved.has_words |= has_words;
                        late.is_due |= has_words;
                        Some(Done::Committed { generation, parts })
                    } else {
                        saved.lacks_words |= !words.is_empty();
                        Some(Done::WriteFailed { generation })
                    }
                }
            }
            Job::Stop { session, end } => {
                // Best effort. Finalize stores it too.
                let _ = store.stop(&session.into(), &end.stored(&end.cutoffs()));
                None
            }
            Job::EndInput {
                generation,
                session,
                cutoff,
                gap,
            } => {
                let source = cutoff.source.into();
                let ended = store.end_input(&session.into(), source, cutoff.frames, gap);
                failure(generation, ended)
            }
            Job::Finalize(finalize) => {
                late.is_due = true;
                Some(finish(&mut store, &finalize, &saved))
            }
            Job::Translations(whole) => {
                late.add(whole);
                None
            }
            Job::Expire => {
                let now = millis(shared.platform.wall());
                // When even the list cannot be read, what is known stays.
                if let Ok(expiry) = store.expire_media(now) {
                    let shown = kept.len();
                    kept.retain(|file| store.has_audio(&file.name));
                    let failed = expiry.failed.len();
                    if kept.len() != shown || failed != shared.state().undeleted_audio {
                        shared.change(|state| {
                            state.kept_audio = kept_audio(&kept);
                            state.undeleted_audio = failed;
                        });
                    }
                }
                None
            }
        };
        if is_listed {
            shared.library_changed();
        }
        if let Some(done) = done {
            let _ = shared.work.send(Work::Done(done));
        }
    }
}

fn failure(generation: Generation, result: Result<(), CoreError>) -> Option<Done> {
    result.err().map(|_| Done::WriteFailed { generation })
}

fn prepare(
    store: &mut Store,
    note: NoteChoice,
    switched: bool,
    setup: &MeetingSetup,
    at: SystemTime,
) -> Result<(SavedSetup, KeepAudio), Blocker> {
    let title = setup.title.as_str();
    let existing = match note {
        NoteChoice::New => None,
        NoteChoice::Existing(note) => Some(note.into()),
    };
    let origin = match (&existing, switched) {
        (None, false) => Origin::Start { title },
        (None, true) => Origin::SwitchMeeting { title },
        (Some(note), false) => Origin::Resume { note },
        (Some(note), true) => Origin::SwitchFolder { note },
    };
    let inputs: Vec<_> = session::Source::ALL
        .into_iter()
        .filter(|source| setup.inputs.contains(*source))
        .map(|source| (source.into(), None))
        .collect();
    let refused = |error: CoreError| match error.code() {
        ErrorCode::RequestInvalid if existing.is_some() => Blocker::PlaceMissing,
        _ => Blocker::SetupNotSaved,
    };
    let attempt = store
        .create_attempt(origin, &inputs, millis(at))
        .map_err(refused)?;
    let saved = SavedSetup {
        session: (&attempt.session).try_into().map_err(refused)?,
        note: (&attempt.note).try_into().map_err(refused)?,
    };
    Ok((saved, attempt.keep_audio))
}

fn commit(store: &mut Store, session: SessionId, parts: &[Part]) -> Result<(), CoreError> {
    let progress: Vec<_> = parts
        .iter()
        .map(|part| Progress {
            source: part.source.into(),
            frame: part.frame,
            session_ns: part.end_ns,
            overflows: &part.overflows,
            samples: &part.samples,
        })
        .collect();
    store.commit_progress(&session.into(), &progress)
}

fn commit_words(
    store: &mut Store,
    session: SessionId,
    words: &[TranscriptPart],
) -> Result<(), CoreError> {
    if words.is_empty() {
        return Ok(());
    }
    store.commit_transcript(&session.into(), words)
}

/// The store decides the outcome from its own offsets. If it cannot, the next launch finishes the
/// session from what is committed.
fn finish(store: &mut Store, job: &Finalize, saved: &Saved) -> Done {
    // The last thing before the end. A gap that cannot be stored must not disappear behind a complete save.
    let tails = job.tails.is_empty() || commit(store, job.session, &job.tails).is_ok();
    let mut has_words = saved.has_words;
    // The store sees from its own offsets whether they are complete.
    if !saved.lacks_words && commit_words(store, job.session, &job.words).is_ok() {
        has_words |= job.words.iter().any(TranscriptPart::has_words);
    }
    let cutoffs = job.end.cutoffs();
    let end = job.end.stored(&cutoffs);
    let finished = store.finalize(&job.session.into(), &end, !(job.complete && tails));
    let (result, ns, audio, missing) = match finished {
        // Audio files that could not be cut back are tried again at the next launch.
        Ok((finished, _)) => {
            let result = match finished.outcome {
                store::Outcome::Saved => SaveResult::Complete,
                store::Outcome::WordsMissing => SaveResult::WordsMissing,
                store::Outcome::Recoverable => SaveResult::Partial,
                store::Outcome::NothingTranscribed => SaveResult::NothingTranscribed,
                store::Outcome::Failed => SaveResult::Nothing,
            };
            (result, finished.saved_ns, finished.audio, finished.missing)
        }
        Err(_) => match saved.ns {
            // Without kept audio, the words are all there is.
            Some(ns) if has_words || saved.keeps_audio => {
                let audio = store.kept_audio(&job.session.into());
                (SaveResult::Partial, ns, audio, Vec::new())
            }
            _ => (SaveResult::Nothing, 0, KeptAudio::NotKept, Vec::new()),
        },
    };
    Done::Finalized {
        operation: job.operation,
        result,
        length: Duration::from_nanos(ns.max(0).cast_unsigned()),
        audio,
        missing,
    }
}

fn millis(time: SystemTime) -> UnixMillis {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
}
