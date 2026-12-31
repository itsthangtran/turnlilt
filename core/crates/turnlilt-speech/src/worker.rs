//! Cuts the audio of each source into segments and has them recognized, on one thread for all
//! sources, because a model computes one thing at a time.

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use std::{io, mem};

use turnlilt_core::UserText;
use turnlilt_core::audio::Resampler;
use turnlilt_core::captions;
use turnlilt_core::session::{Cutoff, Generation, Source};
use turnlilt_core::speech::{SHORT_LOSS, Speech, SpeechAnswer, SpeechEvent, SpeechGap, SpeechSink};

use crate::{DETECTOR_FRAME, Deadline, Engine, Failure, Limit, RATE, Words};

/// How much audio of one source may wait. More is left out of the transcript.
const QUEUE_SECONDS: usize = 10;
/// The same while the engine loads: all audio of the longest load, and what comes in while it is
/// worked through.
const QUEUE_SECONDS_LOADING: usize = 40;
/// Ends the work early enough for the last event to arrive within the limit given to Stop.
const MARGIN: Duration = Duration::from_millis(500);
/// No single call may take longer. Shorter than the queue, so that one stuck call loses no other
/// audio.
const CALL_LIMIT: Duration = Duration::from_secs(9);
/// Loading reads about 500 MB and compiles code for the GPU. The slowest seen took 6.5 s, on a very
/// busy Mac with an M1 Max. A slower Mac gets more than four times that.
const LOAD_LIMIT: Duration = Duration::from_secs(30);
/// An engine that cannot start or keeps crashing is started again after this time, not for every
/// piece of audio.
const RETRY_AFTER: Duration = Duration::from_secs(10);
/// So many failed calls in a row mean that the engine does not work.
const FAILURES: u8 = 2;

// Where a segment begins and ends (docs/architecture/speech.md).
const SPEECH: f32 = 0.5;
const QUIET: f32 = 0.35;
const FRAMES_TO_START: usize = 3; // 96 ms
const FRAMES_TO_END: usize = 19; // 608 ms
/// After this much quiet the sentence may be over, so the open segment is read at once. The last
/// word is whole by then.
const FRAMES_TO_READ: usize = 6; // 192 ms
const PREROLL: usize = RATE as usize * 3 / 10;
/// Speech without a pause is cut here, at the quietest moment of its last seconds. Most sentences
/// end within that time.
const LONGEST: usize = RATE as usize * 15;
const CUT_WITHIN: usize = RATE as usize * 7;
/// Long enough to prefer the pause after a sentence to the one at a comma, or to a short loss.
const CUT_QUIET: usize = RATE as usize / 5;
const CUT_STEP: usize = RATE as usize / 100;
/// Audio before the first partial of a segment. With less of it the first words are wrong more often.
const FIRST_PARTIAL: usize = RATE as usize;
/// New audio between two partials, if the Mac is fast enough. See [`pause_after`].
const PARTIAL_EVERY: usize = RATE as usize / 2;

pub struct SpeechWorker {
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    queues: Mutex<Queues>,
    wake: Condvar,
}

#[derive(Default)]
struct Queues {
    sessions: Vec<SessionQueue>,
    /// Callers that wait for a loaded engine.
    prepares: Vec<SpeechAnswer>,
    /// The engine is not needed any more, unless a session begins.
    release: bool,
    /// It was prepared for a session that has not begun.
    keep: bool,
    /// Ends the load that runs. Stays until its waiting audio was taken over.
    loading: Option<Deadline>,
    closing: bool,
}

/// The callers' side of a session. The thread never holds the lock while it computes.
struct SessionQueue {
    generation: Generation,
    deadline: Deadline,
    /// `None` once the thread has taken it over.
    session: Option<Session>,
    inputs: Vec<InputQueue>,
}

struct InputQueue {
    source: Source,
    rate: u32,
    audio: Audio,
    /// After the last offered frame, queued or left out.
    offered: u64,
    /// The first frame that was left out since the last queued one.
    left_out: Option<u64>,
    cutoff: Option<u64>,
}

#[derive(Default)]
struct Audio {
    samples: Vec<f32>,
    batches: Vec<Batch>,
}

struct Batch {
    frame: u64,
    frames: usize,
    /// How much capture lost right before.
    lost: Duration,
    /// The frames from here to `frame` were left out.
    left_out: Option<u64>,
}

impl SpeechWorker {
    pub fn new(engine: impl Engine + 'static) -> io::Result<Self> {
        Self::with_limits(engine, CALL_LIMIT, RETRY_AFTER)
    }

    fn with_limits(
        engine: impl Engine + 'static,
        call_limit: Duration,
        retry_after: Duration,
    ) -> io::Result<Self> {
        let shared = Arc::new(Shared::default());
        thread::Builder::new()
            .name("turnlilt-speech".into())
            .spawn({
                let shared = Arc::clone(&shared);
                move || {
                    run(Supervisor {
                        engine,
                        shared: &shared,
                        call_limit,
                        retry_after,
                        loaded: false,
                        cut: false,
                        retry_at: None,
                    });
                }
            })?;
        Ok(Self { shared })
    }

    /// Changes the queue of one session and wakes the thread. Does nothing once it has ended.
    fn with(
        &self,
        generation: Generation,
        change: impl FnOnce(&mut SessionQueue, Option<&Deadline>),
    ) {
        let queues = &mut *self.shared.lock();
        if let Some(session) = queues
            .sessions
            .iter_mut()
            .find(|session| session.generation == generation)
        {
            change(session, queues.loading.as_ref());
            self.shared.wake.notify_one();
        }
    }
}

impl Speech for SpeechWorker {
    fn prepare(&self, answer: SpeechAnswer) {
        let mut queues = self.shared.lock();
        queues.prepares.push(answer);
        (queues.keep, queues.release) = (true, false);
        self.shared.wake.notify_one();
    }

    fn release(&self) {
        let mut queues = self.shared.lock();
        queues.keep = false;
        if queues.sessions.is_empty() {
            queues.release = true;
            if let Some(loading) = &queues.loading {
                loading.set(Instant::now());
            }
            self.shared.wake.notify_one();
        }
    }
    fn begin(
        &self,
        generation: Generation,
        inputs: &[(Source, u32)],
        language: Option<&str>,
        sink: SpeechSink,
    ) {
        let deadline = Deadline::default();
        let session = Session {
            generation,
            link: Link {
                sink,
                language: language.map(str::to_owned),
                deadline: deadline.clone(),
                works: Cell::new(None),
                failures: Cell::default(),
            },
            inputs: inputs
                .iter()
                .map(|&(source, rate)| Input::new(generation, source, rate))
                .collect(),
        };
        let mut queues = self.shared.lock();
        (queues.keep, queues.release) = (false, false);
        queues.sessions.push(SessionQueue {
            generation,
            deadline,
            session: Some(session),
            inputs: inputs
                .iter()
                .map(|&(source, rate)| InputQueue {
                    source,
                    rate,
                    audio: Audio::default(),
                    offered: 0,
                    left_out: None,
                    cutoff: None,
                })
                .collect(),
        });
        self.shared.wake.notify_one();
    }

    fn feed(
        &self,
        generation: Generation,
        source: Source,
        frame: u64,
        lost: Duration,
        samples: &[f32],
    ) {
        self.with(generation, |session, loading| {
            let seconds = match loading {
                Some(_) => QUEUE_SECONDS_LOADING,
                None => QUEUE_SECONDS,
            };
            if let Some(input) = session.input(source) {
                input.offer(frame, lost, samples, seconds);
            }
        });
    }

    fn end_input(&self, generation: Generation, cutoff: Cutoff) {
        self.with(generation, |session, _| session.end(cutoff));
    }

    fn stop(&self, generation: Generation, cutoffs: &[Cutoff], within: Duration) {
        let end = Instant::now() + within.saturating_sub(MARGIN);
        self.with(generation, |session, _| {
            session.deadline.set(end);
            for &cutoff in cutoffs {
                session.end(cutoff);
            }
        });
        let queues = self.shared.lock();
        if let (Some(oldest), Some(loading)) = (queues.sessions.first(), &queues.loading)
            && oldest.generation == generation
        {
            loading.set(end);
        }
    }
}

impl Drop for SpeechWorker {
    /// Ends the thread after a running call, but does not wait for it, so that the app can quit.
    fn drop(&mut self) {
        let mut queues = self.shared.lock();
        queues.closing = true;
        if let Some(loading) = &queues.loading {
            loading.set(Instant::now());
        }
        self.shared.wake.notify_one();
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queues> {
        self.queues.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl SessionQueue {
    fn input(&mut self, source: Source) -> Option<&mut InputQueue> {
        self.inputs.iter_mut().find(|input| input.source == source)
    }

    fn end(&mut self, cutoff: Cutoff) {
        if let Some(input) = self.input(cutoff.source) {
            input.cutoff.get_or_insert(cutoff.frames);
        }
    }
}

impl InputQueue {
    fn offer(&mut self, frame: u64, lost: Duration, samples: &[f32], seconds: usize) {
        self.offered = frame + samples.len() as u64;
        if self.audio.samples.len() + samples.len() > self.rate as usize * seconds {
            self.left_out.get_or_insert(frame);
            return;
        }
        self.audio.samples.extend_from_slice(samples);
        self.audio.batches.push(Batch {
            frame,
            frames: samples.len(),
            lost,
            left_out: self.left_out.take(),
        });
    }
}

/// The thread's side of a session.
struct Session {
    generation: Generation,
    link: Link,
    inputs: Vec<Input>,
}

/// Where the results of a session go, and until when.
struct Link {
    sink: SpeechSink,
    language: Option<String>,
    /// Set by Stop, possibly while the thread computes.
    deadline: Deadline,
    /// What was said last about the engine.
    works: Cell<Option<bool>>,
    /// Failed calls in a row: finding speech, and recognizing it.
    failures: Cell<[u8; 2]>,
}

/// The deadline has passed, so nothing more of this session counts.
struct Expired;

/// Counted apart, because a detector that works says nothing about the other model.
#[derive(Clone, Copy)]
enum Task {
    Detect,
    Transcribe,
    /// The final recognizes the same speech again if this fails.
    TranscribeAtPause,
}

/// Loads the engine when it is needed and tells each session whether it works.
struct Supervisor<'a, E> {
    engine: E,
    shared: &'a Shared,
    /// [`CALL_LIMIT`] and [`RETRY_AFTER`], or less in a test.
    call_limit: Duration,
    retry_after: Duration,
    loaded: bool,
    /// The last load had to end early, which says nothing about the engine.
    cut: bool,
    /// Each new session and each `prepare` ends this pause.
    retry_at: Option<Instant>,
}

impl<E: Engine> Supervisor<'_, E> {
    /// Must not be called with the queues locked, because this can take long.
    fn load(&mut self) -> bool {
        self.cut = false;
        if self.loaded {
            return true;
        }
        if self.retry_at.is_some_and(|at| Instant::now() < at) {
            return false;
        }
        // The time of the oldest session, the only one that is worked on. It may begin and stop while
        // this runs.
        let end = Deadline::default();
        {
            let mut queues = self.shared.lock();
            if queues.closing || queues.release {
                return false;
            }
            if let Some(at) = (queues.sessions.first()).and_then(|oldest| oldest.deadline.get()) {
                end.set(at);
            }
            queues.loading = Some(end.clone());
        }
        let limit = Limit::new(Instant::now() + LOAD_LIMIT, end.clone());
        // The second try is for a crash while loading.
        self.loaded =
            self.engine.load(&limit) || (!limit.left().is_zero() && self.engine.load(&limit));
        self.cut = !self.loaded && end.get().is_some_and(|at| Instant::now() >= at);
        self.retry_at = (!self.loaded).then(|| Instant::now() + self.retry_after);
        self.loaded
    }

    fn release(&mut self) {
        self.engine.release();
        self.loaded = false;
    }

    /// Runs one call and drops an answer that comes too late. A call that failed at once gets a
    /// second try, like a load, so words are lost only if one of them fails twice in a row or a call
    /// runs into its limit. After Stop, a call that ran out of time gets another try in the time that
    /// is left, so that an engine that stays stuck leaves an incomplete end instead of a gap in a
    /// complete transcript.
    fn call<T>(
        &mut self,
        link: &Link,
        task: Task,
        mut call: impl FnMut(&mut E, &Limit) -> Result<T, Failure>,
    ) -> Result<Result<T, SpeechGap>, Expired> {
        let mut tried = false;
        loop {
            link.check()?;
            if !self.load() {
                link.check()?;
                // Single failures are forgotten, but a task that was broken has to succeed first.
                let failures = link.failures.get();
                (link.failures).set(failures.map(|n| if n < FAILURES { 0 } else { n }));
                link.works(false);
                return Ok(Err(SpeechGap::NoEngine));
            }
            let limit = Limit::new(Instant::now() + self.call_limit, link.deadline.clone());
            let result = call(&mut self.engine, &limit);
            let lost = matches!(result, Err(Failure::Lost));
            self.loaded = !lost;
            link.check()?;
            let timed_out = result.is_err() && limit.left().is_zero();
            if timed_out && link.deadline.get().is_some() {
                continue;
            }
            if result.is_err() && !timed_out && !mem::replace(&mut tried, true) {
                continue;
            }
            let broken = link.count(task, result.is_ok(), timed_out);
            if broken && lost && !timed_out {
                self.retry_at = Some(Instant::now() + self.retry_after);
            }
            return Ok(result.map_err(|_| SpeechGap::EngineFailed));
        }
    }
}

impl Link {
    fn send(&self, event: SpeechEvent) {
        (self.sink)(event);
    }

    /// Says whether the engine works, if that is new.
    fn works(&self, works: bool) {
        if self.works.replace(Some(works)) != Some(works) {
            self.send(SpeechEvent::Engine { works });
        }
    }

    /// One failure can be the audio. More in a row, or one call that hung, are the engine. Returns
    /// whether this task is broken.
    fn count(&self, task: Task, succeeded: bool, timed_out: bool) -> bool {
        let index = match task {
            Task::Detect => 0,
            // One sentence that is refused says little, so it must not count twice.
            Task::TranscribeAtPause if !succeeded && !timed_out => return false,
            Task::Transcribe | Task::TranscribeAtPause => 1,
        };
        let mut failures = self.failures.get();
        let count = &mut failures[index];
        *count = match (succeeded, timed_out) {
            (true, _) => 0,
            (false, true) => FAILURES,
            (false, false) => count.saturating_add(1),
        };
        self.failures.set(failures);
        let broken = failures[index] >= FAILURES;
        if broken {
            self.works(false);
        } else if failures == [0, 0] {
            self.works(true);
        }
        broken
    }

    fn check(&self) -> Result<(), Expired> {
        match self.deadline.get() {
            Some(end) if Instant::now() >= end => Err(Expired),
            _ => Ok(()),
        }
    }
}

struct Input {
    source: Source,
    detector: u32,
    rate: u32,
    audio: Audio,
    /// All offered frames up to the cutoff are in `audio` or done.
    ending: bool,
    /// Left out right before the cutoff.
    left_out: Option<(u64, u64)>,
    ended: bool,

    // Audio with at most short losses is one run. Positions count its samples at 16 kHz.
    resampler: Resampler,
    first_frame: u64,
    /// After the last frame of the run. `None` before the first run.
    next_frame: Option<u64>,
    /// Frames of the run, with the silence in place of lost ones.
    length: u64,
    fills: VecDeque<Fill>,
    /// How long the forgotten fills were.
    filled: u64,
    samples: Vec<f32>,
    /// Position of `samples[0]`.
    base: usize,
    judged: usize,
    /// End of the last segment.
    settled: usize,
    /// The detector has heard nothing of this run.
    fresh: bool,
    loud: usize,
    quiet: usize,
    open: Option<Open>,

    segments: u32,
    /// Audio that the engine did not judge, reported in one piece.
    failed: Option<(u64, u64, SpeechGap)>,
}

/// Silence in the place of lost audio.
struct Fill {
    /// Frames of the run before it, with earlier fills.
    at: u64,
    frames: u64,
}

struct Open {
    segment: u32,
    start: usize,
    /// Where the detector heard speech first and last, without the quiet around it.
    spoken: (usize, usize),
    /// End of the last frame that the detector was sure about. Before `start` if that was in the
    /// segment that was cut.
    sure: usize,
    revision: u32,
    text: UserText,
    /// Of the text.
    language: Option<String>,
    /// Position up to which the last partial went.
    tried: usize,
    /// New audio before the next partial. `None` after one failed, to keep the time for the final.
    pause: Option<usize>,
    /// The speaker has just paused, and no text says so yet.
    paused: bool,
}

impl Open {
    /// The text has every word: it was read after the last one, and only quiet came since.
    const fn is_read(&self) -> bool {
        self.pause.is_some() && self.tried >= self.spoken.1 + FRAMES_TO_READ * DETECTOR_FRAME
    }

    /// The text that it has now, which is not final.
    fn revised(&self, source: Source, end_frame: u64, at_pause: bool) -> SpeechEvent {
        SpeechEvent::Revised {
            source,
            segment: self.segment,
            revision: self.revision,
            end_frame,
            text: self.text.clone(),
            language: self.language.clone(),
            is_final: false,
            at_pause,
        }
    }
}

fn run(mut engine: Supervisor<'_, impl Engine>) {
    let shared = engine.shared;
    let mut sessions: Vec<Session> = Vec::new();
    loop {
        let mut prepares;
        {
            let mut queues = shared.lock();
            loop {
                if queues.closing {
                    return;
                }
                queues.hand_over(&mut sessions);
                if queues.release || !queues.prepares.is_empty() || next(&sessions).is_some() {
                    prepares = mem::take(&mut queues.prepares);
                    break;
                }
                let deadline = sessions
                    .iter()
                    .filter_map(|session| session.link.deadline.get())
                    .min();
                queues = match deadline {
                    Some(at) => {
                        let left = at.saturating_duration_since(Instant::now());
                        let waited = shared.wake.wait_timeout(queues, left);
                        waited.unwrap_or_else(PoisonError::into_inner).0
                    }
                    None => (shared.wake.wait(queues)).unwrap_or_else(PoisonError::into_inner),
                };
            }
        }
        if !prepares.is_empty() {
            engine.retry_at = None;
            let works = engine.load();
            let mut queues = shared.lock();
            if !engine.cut || queues.release || queues.closing {
                // The session that this was for can be over, or `release` came meanwhile.
                queues.release |= queues.sessions.is_empty() && !queues.keep;
                drop(queues);
                for answer in prepares {
                    answer(works);
                }
                continue;
            }
            // The time of a session was over. That one ends now, and then this loads again.
            prepares.append(&mut queues.prepares);
            queues.prepares = prepares;
        }
        if mem::take(&mut shared.lock().release) {
            engine.release();
            continue;
        }
        let Some(at) = next(&sessions) else {
            continue;
        };
        let complete = match sessions[at].work(&mut engine) {
            Ok(()) if sessions[at].inputs.iter().any(|input| !input.ended) => continue,
            Ok(()) => true,
            Err(Expired) => false,
        };
        let session = sessions.remove(at);
        let idle = {
            let mut queues = shared.lock();
            (queues.sessions).retain(|queue| queue.generation != session.generation);
            queues.sessions.is_empty() && !queues.keep
        };
        session.link.send(SpeechEvent::Ended { complete });
        if idle {
            engine.release();
        }
    }
}

/// The session to work on. Only the oldest, so that a call for a newer one cannot make its end
/// late. One whose time is over needs no call.
fn next(sessions: &[Session]) -> Option<usize> {
    (sessions
        .iter()
        .position(|session| session.link.check().is_err()))
    .or_else(|| sessions.first()?.has_work().then_some(0))
}

impl Queues {
    /// Moves new sessions and waiting audio to the thread. Swaps buffers and copies nothing.
    fn hand_over(&mut self, sessions: &mut Vec<Session>) {
        for queue in &mut self.sessions {
            sessions.extend(queue.session.take());
            let Some(session) = sessions
                .iter_mut()
                .find(|session| session.generation == queue.generation)
            else {
                continue;
            };
            for (queue, input) in queue.inputs.iter_mut().zip(&mut session.inputs) {
                if input.audio.batches.is_empty() {
                    mem::swap(&mut queue.audio, &mut input.audio);
                }
                input.ending = queue.audio.batches.is_empty()
                    && queue.cutoff.is_some_and(|cutoff| queue.offered >= cutoff);
                if input.ending {
                    let left_out = queue.left_out.take().map(|from| (from, queue.offered));
                    input.left_out = input.left_out.or(left_out);
                }
            }
        }
        let mut inputs = self.sessions.iter().flat_map(|session| &session.inputs);
        if inputs.all(|input| input.audio.batches.is_empty()) {
            self.loading = None;
        }
    }
}

impl Session {
    fn has_work(&self) -> bool {
        self.link.works.get().is_none()
            || self.inputs.iter().all(|input| input.ended)
            || self.next_input().is_some()
            || self.next_partial().is_some()
    }

    /// The input with the most waiting audio, or one that only has to end.
    fn next_input(&self) -> Option<usize> {
        (0..self.inputs.len())
            .filter(|&i| {
                let input = &self.inputs[i];
                !input.ended && (input.ending || !input.audio.batches.is_empty())
            })
            .max_by(|&a, &b| {
                let seconds = |i: usize| {
                    let input = &self.inputs[i];
                    input.audio.samples.len() as f64 / f64::from(input.rate)
                };
                seconds(a).total_cmp(&seconds(b))
            })
    }

    /// Only used when no audio waits. After Stop the finals get all the time.
    fn next_partial(&self) -> Option<usize> {
        if self.link.deadline.get().is_some() {
            return None;
        }
        (0..self.inputs.len())
            .filter_map(|i| Some((self.inputs[i].partial_due()?, i)))
            .max()
            .map(|(_, i)| i)
    }

    fn work(&mut self, engine: &mut Supervisor<impl Engine>) -> Result<(), Expired> {
        self.link.check()?;
        if self.link.works.get().is_none() {
            // A new meeting does not wait for the next retry.
            engine.retry_at = None;
            let works = engine.load();
            self.link.check()?;
            self.link.works(works);
        } else if let Some(i) = self.next_input() {
            let input = &mut self.inputs[i];
            input.hear(engine, &self.link)?;
            if input.ending {
                input.finish(engine, &self.link)?;
            }
        } else if let Some(i) = self.next_partial() {
            self.inputs[i].partial(engine, &self.link)?;
        }
        Ok(())
    }
}

impl Input {
    fn new(generation: Generation, source: Source, rate: u32) -> Self {
        Self {
            source,
            // After a switch two sessions can overlap.
            detector: generation.0 as u32 * 2 + source as u32,
            rate,
            audio: Audio::default(),
            ending: false,
            left_out: None,
            ended: false,
            resampler: Resampler::new(rate, RATE),
            first_frame: 0,
            next_frame: None,
            length: 0,
            fills: VecDeque::new(),
            filled: 0,
            samples: Vec::new(),
            base: 0,
            judged: 0,
            settled: 0,
            fresh: true,
            loud: 0,
            quiet: 0,
            open: None,
            segments: 0,
            failed: None,
        }
    }

    /// The accepted frame at a position of the current run. All of a fill is at the same one.
    fn frame(&self, position: usize) -> u64 {
        let at = position as u64 * u64::from(self.rate) / u64::from(RATE);
        let silence = |fill: &Fill| at.saturating_sub(fill.at).min(fill.frames);
        let silence = self.filled + self.fills.iter().map(silence).sum::<u64>();
        let frame = self.first_frame + at - silence;
        frame.min(self.next_frame.unwrap_or(frame))
    }

    /// Puts silence in the place of lost audio, so that the engine hears the words at their true
    /// distance. False if so much was lost that a word may be gone: then the run has to end.
    fn fill(&mut self, lost: Duration) -> bool {
        let rate = u128::from(self.rate);
        let frames = |time: Duration| (time.as_nanos() * rate / 1_000_000_000) as u64;
        let second = u64::from(self.rate);
        // Losses that begin within a second can hit the same words.
        let near = self
            .fills
            .iter()
            .filter(|fill| self.length - fill.at < second);
        let near: u64 = near.map(|fill| fill.frames).sum();
        let lost = frames(lost);
        if lost == 0 {
            return true;
        }
        if near + lost >= frames(SHORT_LOSS) {
            return false;
        }
        let silence = [0.0; 256];
        let mut left = lost as usize;
        while left > 0 {
            let count = left.min(silence.len());
            self.resampler.push(&silence[..count], &mut self.samples);
            left -= count;
        }
        self.fills.push_back(Fill {
            at: self.length,
            frames: lost,
        });
        self.length += lost;
        true
    }

    /// Forgets the fills that no position can reach any more.
    fn forget_fills(&mut self) {
        let base = self.base as u64 * u64::from(self.rate) / u64::from(RATE);
        while let Some(fill) = self.fills.front()
            && fill.at + fill.frames <= base
            && self.length - fill.at >= u64::from(self.rate)
        {
            self.filled += fill.frames;
            self.fills.pop_front();
        }
    }

    fn arrived(&self) -> usize {
        self.base + self.samples.len()
    }

    /// Works through the audio that was handed over.
    fn hear(&mut self, engine: &mut Supervisor<impl Engine>, link: &Link) -> Result<(), Expired> {
        let mut audio = mem::take(&mut self.audio);
        let mut waiting = audio.samples.as_slice();
        for batch in audio.batches.drain(..) {
            let (samples, rest) = waiting.split_at(batch.frames);
            waiting = rest;
            if self.next_frame != Some(batch.frame) || !self.fill(batch.lost) {
                self.end_run(engine, link)?;
                if let Some(from) = batch.left_out {
                    self.report(link, from, batch.frame, SpeechGap::QueueFull);
                }
                self.first_frame = batch.frame;
            }
            self.next_frame = Some(batch.frame + batch.frames as u64);
            self.length += batch.frames as u64;
            self.resampler.push(samples, &mut self.samples);
        }
        audio.samples.clear();
        self.audio = audio; // keeps the buffers for the next swap
        self.judge(engine, link)
    }

    /// The cutoff is reached.
    fn finish(&mut self, engine: &mut Supervisor<impl Engine>, link: &Link) -> Result<(), Expired> {
        self.end_run(engine, link)?;
        if let Some((from, to)) = self.left_out.take() {
            self.report(link, from, to, SpeechGap::QueueFull);
        }
        self.ended = true;
        Ok(())
    }

    /// Settles everything before a jump or the cutoff, and prepares for a new run.
    fn end_run(
        &mut self,
        engine: &mut Supervisor<impl Engine>,
        link: &Link,
    ) -> Result<(), Expired> {
        let Some(end) = self.next_frame else {
            return Ok(());
        };
        self.resampler.finish(&mut self.samples);
        self.judge(engine, link)?;
        if self.open.is_some() {
            self.close(self.arrived(), engine, link)?;
        }
        self.report_failed(link);
        link.send(SpeechEvent::Heard {
            source: self.source,
            through_frame: end,
        });
        self.resampler.reset();
        self.samples.clear();
        self.fills.clear();
        (self.length, self.filled) = (0, 0);
        (self.base, self.judged, self.settled) = (0, 0, 0);
        (self.loud, self.quiet, self.fresh) = (0, 0, true);
        Ok(())
    }

    /// Finds where speech starts and ends in the new audio.
    fn judge(&mut self, engine: &mut Supervisor<impl Engine>, link: &Link) -> Result<(), Expired> {
        let frames = (self.arrived() - self.judged) / DETECTOR_FRAME;
        if frames == 0 {
            return Ok(());
        }
        let audio = &self.samples[self.judged - self.base..][..frames * DETECTOR_FRAME];
        let (first, detector, fresh) = (self.judged, self.detector, self.fresh);
        match engine.call(link, Task::Detect, |engine, limit| {
            engine.detect(detector, fresh, audio, limit)
        })? {
            Ok(probabilities) => {
                self.fresh = false;
                self.report_failed(link);
                for probability in probabilities {
                    self.judged += DETECTOR_FRAME;
                    self.step(probability, engine, link)?;
                }
            }
            Err(reason) => {
                // Nobody knows whether this audio has speech. What came before still counts.
                if self.open.is_some() {
                    self.close(first, engine, link)?;
                }
                // So does speech that was too short so far to open a segment.
                let start = (first - self.loud * DETECTOR_FRAME).max(self.settled);
                self.judged += frames * DETECTOR_FRAME;
                self.settled = self.judged;
                (self.loud, self.fresh) = (0, true);
                let (from, to) = (self.frame(start), self.frame(self.judged));
                self.fail(link, from, to, reason);
            }
        }
        // A segment can begin this much before the detector is sure.
        let needed = match &self.open {
            Some(open) => open.start,
            None => (self.judged)
                .saturating_sub(PREROLL + FRAMES_TO_START * DETECTOR_FRAME)
                .max(self.settled),
        };
        if self.open.is_none() && self.failed.is_none() {
            link.send(SpeechEvent::Heard {
                source: self.source,
                through_frame: self.frame(needed),
            });
        }
        self.samples.drain(..needed - self.base);
        self.base = needed;
        self.forget_fills();
        Ok(())
    }

    /// Applies the detector's answer for the frame that ends at `judged`.
    fn step(
        &mut self,
        probability: f32,
        engine: &mut Supervisor<impl Engine>,
        link: &Link,
    ) -> Result<(), Expired> {
        let Some(open) = &mut self.open else {
            self.loud = if probability >= SPEECH {
                self.loud + 1
            } else {
                0
            };
            if self.loud == FRAMES_TO_START {
                let start = (self.judged)
                    .saturating_sub(PREROLL + FRAMES_TO_START * DETECTOR_FRAME)
                    .max(self.settled);
                let spoken = (self.judged - FRAMES_TO_START * DETECTOR_FRAME, self.judged);
                self.begin(link, start, spoken, self.judged, FIRST_PARTIAL);
                self.quiet = 0;
            }
            return Ok(());
        };
        self.quiet = if probability < QUIET {
            self.quiet + 1
        } else {
            open.spoken.1 = self.judged;
            0
        };
        // Speech that goes on takes back what nobody has read yet.
        open.paused = match self.quiet {
            0 => false,
            FRAMES_TO_READ => true,
            _ => open.paused,
        };
        if probability >= SPEECH {
            open.sure = self.judged;
        }
        if self.quiet >= FRAMES_TO_END {
            self.close(self.judged, engine, link)?;
            self.loud = 0;
        } else if self.judged - open.start >= LONGEST {
            self.cut(engine, link)?;
        }
        Ok(())
    }

    /// Opens a segment. Its first partial waits for this much audio.
    fn begin(
        &mut self,
        link: &Link,
        start: usize,
        spoken: (usize, usize),
        sure: usize,
        pause: usize,
    ) {
        self.open = Some(Open {
            segment: self.segments,
            start,
            spoken,
            sure,
            revision: 0,
            text: UserText::default(),
            language: None,
            tried: start,
            pause: Some(pause),
            paused: false,
        });
        link.send(SpeechEvent::Opened {
            source: self.source,
            segment: self.segments,
            start_frame: self.frame(start),
        });
        self.segments += 1;
    }

    /// Ends the open segment at its quietest recent moment. The next one begins right there, because
    /// the detector has already heard the words after it.
    fn cut(&mut self, engine: &mut Supervisor<impl Engine>, link: &Link) -> Result<(), Expired> {
        let Some(open) = &self.open else {
            return Ok(());
        };
        let (sure, last) = (open.sure, open.spoken.1);
        // A sound that the detector was never sure about ends here, or it would go on forever.
        let at = if sure > open.start {
            self.quietest()
        } else {
            self.judged
        };
        self.close(at, engine, link)?;
        self.loud = 0;
        // The text can be stored now. Without a pause there is no other moment for that.
        link.send(SpeechEvent::Heard {
            source: self.source,
            through_frame: self.frame(at),
        });
        if last > at {
            // At once, so that words that were already shown come back soon.
            self.begin(link, at, (at, last), sure, 0);
        }
        Ok(())
    }

    /// The middle of the quietest moment in the last seconds.
    fn quietest(&self) -> usize {
        let from = self.judged - CUT_WITHIN;
        let audio = &self.samples[from - self.base..self.judged - self.base];
        let level = |at: usize| audio[at..at + CUT_QUIET].iter().map(|x| x * x).sum::<f32>();
        let quietest = (0..=CUT_WITHIN - CUT_QUIET)
            .step_by(CUT_STEP)
            .map(|at| (at, level(at)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        quietest.map_or(self.judged, |(at, _)| from + at + CUT_QUIET / 2)
    }

    /// Gives the open segment its final. It is recognized once more for that, unless a text has every
    /// word already. The segment stays open if the deadline passes first.
    fn close(
        &mut self,
        end: usize,
        engine: &mut Supervisor<impl Engine>,
        link: &Link,
    ) -> Result<(), Expired> {
        let Some(open) = &self.open else {
            return Ok(());
        };
        let result = if open.is_read() && end >= open.spoken.1 {
            link.check()?;
            Ok(Words {
                text: open.text.clone(),
                language: open.language.clone(),
                times: Vec::new(),
            })
        } else {
            let audio = &self.samples[open.start - self.base..end - self.base];
            engine.call(link, Task::Transcribe, |engine, limit| {
                engine.transcribe(audio, link.language.as_deref(), limit)
            })?
        };
        let (segment, revision) = (open.segment, open.revision + 1);
        let (text, language) = match result {
            Ok(words) => (words.text, words.language),
            Err(reason) => {
                let (from, to) = open.spoken;
                self.report(link, self.frame(from), self.frame(to.min(end)), reason);
                (UserText::default(), None)
            }
        };
        link.send(SpeechEvent::Revised {
            source: self.source,
            segment,
            revision,
            end_frame: self.frame(end),
            text,
            language,
            is_final: true,
            at_pause: false,
        });
        self.open = None;
        self.settled = end;
        Ok(())
    }

    /// Whether the speaker has just paused and how much new audio the open segment has, if one of
    /// them is a reason for a partial.
    fn partial_due(&self) -> Option<(bool, usize)> {
        let open = self.open.as_ref()?;
        let new = self.arrived() - open.tried;
        (new >= open.pause? || open.paused).then_some((open.paused, new))
    }

    fn partial(
        &mut self,
        engine: &mut Supervisor<impl Engine>,
        link: &Link,
    ) -> Result<(), Expired> {
        let arrived = self.arrived();
        let end_frame = self.frame(arrived);
        let Some(open) = &mut self.open else {
            return Ok(());
        };
        let at_pause = mem::take(&mut open.paused);
        let task = if at_pause {
            Task::TranscribeAtPause
        } else {
            Task::Transcribe
        };
        let audio = &self.samples[open.start - self.base..];
        let began = Instant::now();
        let result = engine.call(link, task, |engine, limit| {
            engine.transcribe(audio, link.language.as_deref(), limit)
        })?;
        open.tried = arrived;
        open.pause = result.is_ok().then(|| pause_after(began.elapsed()));
        let Ok(words) = result else {
            return Ok(());
        };
        if let Some((text, end)) = finished(&words) {
            let end = open.start + end;
            // Times that make no sense cut nothing.
            if (open.start + 1..=self.judged).contains(&end) {
                self.settle_sentences(&words, text, end, at_pause, link);
                return Ok(());
            }
        }
        if words.text != open.text || at_pause && !words.text.as_str().is_empty() {
            open.revision += 1;
            (open.text, open.language) = (words.text, words.language);
            link.send(open.revised(self.source, end_frame, at_pause));
        }
        Ok(())
    }

    /// Ends the open segment after its finished sentences. The next one begins right there with the
    /// words after them, so nothing is recognized again, and later calls get less audio.
    fn settle_sentences(
        &mut self,
        words: &Words,
        finished: usize,
        end: usize,
        at_pause: bool,
        link: &Link,
    ) {
        let Some(before) = self.open.take() else {
            return;
        };
        let (text, rest) = words.text.as_str().split_at(finished);
        let end_frame = self.frame(end);
        link.send(SpeechEvent::Revised {
            source: self.source,
            segment: before.segment,
            revision: before.revision + 1,
            end_frame,
            text: text.trim_end().into(),
            language: words.language.clone(),
            is_final: true,
            at_pause: false,
        });
        self.settled = end;
        link.send(SpeechEvent::Heard {
            source: self.source,
            through_frame: end_frame,
        });
        self.begin(link, end, (end, before.spoken.1.max(end)), before.sure, 0);
        let read_to = self.frame(before.tried);
        if let Some(open) = &mut self.open {
            (open.tried, open.pause) = (before.tried, before.pause);
            open.revision = 1;
            (open.text, open.language) = (rest.into(), words.language.clone());
            link.send(open.revised(self.source, read_to, at_pause));
        }
    }

    fn report(&self, link: &Link, start_frame: u64, end_frame: u64, reason: SpeechGap) {
        if start_frame == end_frame {
            return; // only a fill, and capture reports what was lost there
        }
        link.send(SpeechEvent::Gap {
            source: self.source,
            start_frame,
            end_frame,
            reason,
        });
    }

    /// Adds to the audio that was not judged. An outage gives one gap with its first reason, not one
    /// per batch.
    fn fail(&mut self, link: &Link, from: u64, to: u64, reason: SpeechGap) {
        match &mut self.failed {
            Some((_, end, _)) if *end == from => *end = to,
            _ => {
                self.report_failed(link);
                self.failed = Some((from, to, reason));
            }
        }
    }

    fn report_failed(&mut self, link: &Link) {
        if let Some((from, to, reason)) = self.failed.take() {
            self.report(link, from, to, reason);
        }
    }
}

/// Where the finished sentences end: in the text, and as samples of the audio, between the last word
/// and the next one. As for the captions, a sentence is finished once more words follow it. `None`
/// if there is none, or if the times do not fit the text.
fn finished(words: &Words) -> Option<(usize, usize)> {
    let text = words.text.as_str().trim_end();
    let mut lines = captions::split(text);
    let rest = lines.pop()?;
    if lines.is_empty() || text.split_whitespace().count() != words.times.len() {
        return None;
    }
    let next = words.times.len() - rest.split_whitespace().count();
    let ((_, end), (start, _)) = (words.times[next - 1], words.times[next]);
    let between = u64::from(end).midpoint(u64::from(start)) * u64::from(RATE) / 1000;
    Some((text.len() - rest.len(), between as usize))
}

/// New audio before the next partial of the segment, after one that took this long. While both
/// sources speak without a pause, partials take at most half of the time. A slow Mac then shows text
/// less often and usually finishes it no later. The first partial of a segment does not wait for
/// this, so many short segments can take more.
fn pause_after(cost: Duration) -> usize {
    PARTIAL_EVERY.max((4.0 * cost.as_secs_f64() * f64::from(RATE)) as usize)
}

#[cfg(test)]
mod tests;
