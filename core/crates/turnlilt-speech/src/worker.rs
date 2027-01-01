use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use std::{io, mem};

use turnlilt_core::UserText;
use turnlilt_core::audio::Resampler;
use turnlilt_core::captions;
use turnlilt_core::session::{Cutoff, Generation, Source};
use turnlilt_core::speech::{SHORT_LOSS, Speech, SpeechAnswer, SpeechEvent, SpeechGap, SpeechSink};
use turnlilt_helper::WorkerThread;

use crate::echo::{Cleaned, EchoCanceller};
use crate::{DETECTOR_FRAME, Deadline, Engine, Failure, Limit, RATE, Words};

const QUEUE_SECONDS: usize = 10;
const QUEUE_SECONDS_LOADING: usize = 40;
const TIME_FOR_THE_LAST_EVENT: Duration = Duration::from_millis(500);
const CALL_LIMIT: Duration = Duration::from_secs(9);
const LOAD_LIMIT: Duration = Duration::from_secs(30);
const SLOWEST_LOAD_SEEN: Duration = Duration::from_millis(6500);
const RETRY_AFTER: Duration = Duration::from_secs(10);
const FAILURES_OF_A_BROKEN_ENGINE: u8 = 2;
const _: () = assert!(
    CALL_LIMIT.as_secs() < QUEUE_SECONDS as u64,
    "one stuck call must lose no other audio"
);
const _: () = assert!(
    LOAD_LIMIT.as_secs() < QUEUE_SECONDS_LOADING as u64,
    "all audio of the longest load must fit"
);
const _: () = assert!(
    LOAD_LIMIT.as_millis() > 4 * SLOWEST_LOAD_SEEN.as_millis(),
    "a slower Mac must have the time to load"
);

const SPEECH: f32 = 0.5;
const QUIET: f32 = 0.35;
const FRAME_MS: usize = DETECTOR_FRAME * 1000 / RATE as usize;
const FRAMES_TO_START: usize = 96 / FRAME_MS;
const FRAMES_TO_END: usize = 608 / FRAME_MS;
const FRAMES_TO_READ: usize = 192 / FRAME_MS;
const PREROLL: usize = RATE as usize * 3 / 10;
const PREROLL_OF_A_VOICE_THAT_ECHO_CAN_HIDE: usize = RATE as usize * 45 / 100;
const LONGEST_SEGMENT: usize = RATE as usize * 15;
const CUT_WITHIN: usize = RATE as usize * 7;
const CUT_QUIET: usize = RATE as usize / 5;
const CUT_STEP: usize = RATE as usize / 100;
const _: () = assert!(
    (CUT_QUIET * 1000 / RATE as usize) as u128 > SHORT_LOSS.as_millis(),
    "the silence for a short loss must not look like the pause after a sentence"
);
const AUDIO_BEFORE_FIRST_PARTIAL: usize = RATE as usize;
const LEAST_AUDIO_BETWEEN_PARTIALS: usize = RATE as usize / 2;

pub struct SpeechWorker {
    shared: Arc<Shared>,
    _waited_for: WorkerThread,
}

#[derive(Default)]
struct Shared {
    queues: Mutex<Queues>,
    wake: Condvar,
}

#[derive(Default)]
struct Queues {
    sessions: Vec<SessionQueue>,
    prepares: Vec<SpeechAnswer>,
    release: bool,
    prepared_for_a_session: bool,
    loading: Option<Deadline>,
    closing: bool,
}

struct SessionQueue {
    generation: Generation,
    deadline: Deadline,
    not_taken_over: Option<Session>,
    inputs: Vec<InputQueue>,
}

struct InputQueue {
    source: Source,
    rate: u32,
    audio: Audio,
    offered_to: u64,
    left_out_from: Option<u64>,
    cutoff: Option<u64>,
}

#[derive(Default)]
struct Audio {
    samples: Vec<f32>,
    batches: Vec<Batch>,
}

struct Batch {
    frame: u64,
    start_ns: i64,
    frames: usize,
    lost_before: Duration,
    left_out_from: Option<u64>,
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
        let thread = WorkerThread::start("turnlilt-speech", {
            let shared = Arc::clone(&shared);
            move || {
                run(Supervisor {
                    engine,
                    shared: &shared,
                    call_limit,
                    retry_after,
                    loaded: false,
                    ended_early: false,
                    retry_at: None,
                });
            }
        })?;
        Ok(Self {
            shared,
            _waited_for: thread,
        })
    }

    fn change_session(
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

impl SpeechWorker {
    fn begin_with(
        &self,
        generation: Generation,
        inputs: &[(Source, u32)],
        language: Option<&str>,
        sink: SpeechSink,
        echo: Option<EchoCanceller>,
    ) {
        let deadline = Deadline::default();
        let session = Session {
            generation,
            link: Link {
                sink,
                language: language.map(str::to_owned),
                deadline: deadline.clone(),
                said_works: Cell::new(None),
                failures_in_a_row: Cell::default(),
            },
            inputs: inputs
                .iter()
                .map(|&(source, rate)| {
                    let cleans = echo.is_some() && source == Source::Microphone;
                    Input::new(generation, source, rate, cleans)
                })
                .collect(),
            echo,
        };
        let mut queues = self.shared.lock();
        (queues.prepared_for_a_session, queues.release) = (false, false);
        queues.sessions.push(SessionQueue {
            generation,
            deadline,
            not_taken_over: Some(session),
            inputs: inputs
                .iter()
                .map(|&(source, rate)| InputQueue {
                    source,
                    rate,
                    audio: Audio::default(),
                    offered_to: 0,
                    left_out_from: None,
                    cutoff: None,
                })
                .collect(),
        });
        self.shared.wake.notify_one();
    }
}

impl Speech for SpeechWorker {
    fn prepare(&self, answer: SpeechAnswer) {
        let mut queues = self.shared.lock();
        queues.prepares.push(answer);
        (queues.prepared_for_a_session, queues.release) = (true, false);
        self.shared.wake.notify_one();
    }

    fn release(&self) {
        let mut queues = self.shared.lock();
        queues.prepared_for_a_session = false;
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
        let sources = inputs.iter().map(|&(source, _)| source);
        let hears_the_mac = Source::ALL
            .iter()
            .all(|source| sources.clone().any(|it| it == *source));
        let echo = hears_the_mac.then(EchoCanceller::new);
        self.begin_with(generation, inputs, language, sink, echo);
    }

    fn feed(
        &self,
        generation: Generation,
        source: Source,
        frame: u64,
        start_ns: i64,
        lost: Duration,
        samples: &[f32],
    ) {
        self.change_session(generation, |session, loading| {
            let seconds = match loading {
                Some(_) => QUEUE_SECONDS_LOADING,
                None => QUEUE_SECONDS,
            };
            if let Some(input) = session.input(source) {
                input.offer(frame, start_ns, lost, samples, seconds);
            }
        });
    }

    fn end_input(&self, generation: Generation, cutoff: Cutoff) {
        self.change_session(generation, |session, _| session.end(cutoff));
    }

    fn stop(&self, generation: Generation, cutoffs: &[Cutoff], within: Duration) {
        let end = Instant::now() + within.saturating_sub(TIME_FOR_THE_LAST_EVENT);
        self.change_session(generation, |session, _| {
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
    fn drop(&mut self) {
        let mut queues = self.shared.lock();
        queues.closing = true;
        let calls = queues.sessions.iter().map(|session| &session.deadline);
        for running in calls.chain(&queues.loading) {
            running.set(Instant::now());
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
    fn offer(
        &mut self,
        frame: u64,
        start_ns: i64,
        lost: Duration,
        samples: &[f32],
        seconds: usize,
    ) {
        self.offered_to = frame + samples.len() as u64;
        if self.audio.samples.len() + samples.len() > self.rate as usize * seconds {
            self.left_out_from.get_or_insert(frame);
            return;
        }
        self.audio.samples.extend_from_slice(samples);
        self.audio.batches.push(Batch {
            frame,
            start_ns,
            frames: samples.len(),
            lost_before: lost,
            left_out_from: self.left_out_from.take(),
        });
    }
}

struct Session {
    generation: Generation,
    link: Link,
    inputs: Vec<Input>,
    echo: Option<EchoCanceller>,
}

struct Link {
    sink: SpeechSink,
    language: Option<String>,
    deadline: Deadline,
    said_works: Cell<Option<bool>>,
    failures_in_a_row: Cell<[u8; 2]>,
}

struct Expired;

#[derive(Clone, Copy)]
enum Task {
    Detect,
    Transcribe,
    TranscribeAtPause,
}

struct Supervisor<'a, E> {
    engine: E,
    shared: &'a Shared,
    call_limit: Duration,
    retry_after: Duration,
    loaded: bool,
    ended_early: bool,
    retry_at: Option<Instant>,
}

impl<E: Engine> Supervisor<'_, E> {
    fn load(&mut self) -> bool {
        self.ended_early = false;
        if self.loaded {
            return true;
        }
        if self.retry_at.is_some_and(|at| Instant::now() < at) {
            return false;
        }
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
        self.loaded =
            self.engine.load(&limit) || (!limit.left().is_zero() && self.engine.load(&limit));
        self.ended_early = !self.loaded && end.get().is_some_and(|at| Instant::now() >= at);
        self.retry_at = (!self.loaded).then(|| Instant::now() + self.retry_after);
        self.loaded
    }

    fn release(&mut self) {
        self.engine.release();
        self.loaded = false;
    }

    fn call<T>(
        &mut self,
        link: &Link,
        task: Task,
        mut call: impl FnMut(&mut E, &Limit) -> Result<T, Failure>,
    ) -> Result<Result<T, SpeechGap>, Expired> {
        let mut second_try = false;
        loop {
            link.check()?;
            if !self.load() {
                link.check()?;
                let only_broken = |n| {
                    if n < FAILURES_OF_A_BROKEN_ENGINE {
                        0
                    } else {
                        n
                    }
                };
                (link.failures_in_a_row).set(link.failures_in_a_row.get().map(only_broken));
                link.say_works(false);
                return Ok(Err(SpeechGap::NoEngine));
            }
            let limit = Limit::new(Instant::now() + self.call_limit, link.deadline.clone());
            let result = call(&mut self.engine, &limit);
            let lost = matches!(result, Err(Failure::Lost));
            self.loaded = !lost;
            link.check()?;
            let timed_out = result.is_err() && limit.left().is_zero();
            let stopped = link.deadline.get().is_some();
            if timed_out && stopped {
                continue;
            }
            if result.is_err() && !timed_out && !mem::replace(&mut second_try, true) {
                continue;
            }
            let broken = link.count_and_tell_if_broken(task, result.is_ok(), timed_out);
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

    fn say_works(&self, works: bool) {
        if self.said_works.replace(Some(works)) != Some(works) {
            self.send(SpeechEvent::Engine { works });
        }
    }

    fn count_and_tell_if_broken(&self, task: Task, succeeded: bool, timed_out: bool) -> bool {
        let index = match task {
            Task::Detect => 0,
            Task::TranscribeAtPause if !succeeded && !timed_out => return false,
            Task::Transcribe | Task::TranscribeAtPause => 1,
        };
        let mut failures_in_a_row = self.failures_in_a_row.get();
        let count = &mut failures_in_a_row[index];
        *count = match (succeeded, timed_out) {
            (true, _) => 0,
            (false, true) => FAILURES_OF_A_BROKEN_ENGINE,
            (false, false) => count.saturating_add(1),
        };
        self.failures_in_a_row.set(failures_in_a_row);
        let broken = failures_in_a_row[index] >= FAILURES_OF_A_BROKEN_ENGINE;
        if broken {
            self.say_works(false);
        } else if failures_in_a_row == [0, 0] {
            self.say_works(true);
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
    ending: bool,
    left_out_before_cutoff: Option<(u64, u64)>,
    ended: bool,

    cleans: bool,
    resampler: Resampler,
    resampled: Vec<f32>,
    run_start: u64,
    run_position: i64,
    run_end: Option<u64>,
    run_frames: u64,
    fills: VecDeque<Fill>,
    forgotten_silence: u64,
    samples: Vec<f32>,
    samples_from: usize,
    cleaned: Cleaned,
    judged: usize,
    settled_to: usize,
    detector_is_fresh: bool,
    loud: usize,
    quiet: usize,
    open: Option<Open>,

    segments: u32,
    not_judged: Option<(u64, u64, SpeechGap)>,
}

struct Fill {
    at: u64,
    frames: u64,
}

struct Open {
    segment: u32,
    start: usize,
    spoken: (usize, usize),
    last_sure: usize,
    revision: u32,
    text: UserText,
    language: Option<String>,
    read_to: usize,
    audio_before_next_partial: Option<usize>,
    pause_is_unread: bool,
}

impl Open {
    const fn text_has_every_word(&self) -> bool {
        self.audio_before_next_partial.is_some()
            && self.read_to >= self.spoken.1 + FRAMES_TO_READ * DETECTOR_FRAME
    }

    fn partial(&self, source: Source, end_frame: u64, at_pause: bool) -> SpeechEvent {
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
                let has_work = session_to_work_on(&sessions).is_some();
                if queues.release || !queues.prepares.is_empty() || has_work {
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
            if !engine.ended_early || queues.release || queues.closing {
                queues.release |= queues.sessions.is_empty() && !queues.prepared_for_a_session;
                drop(queues);
                for answer in prepares {
                    answer(works);
                }
                continue;
            }
            prepares.append(&mut queues.prepares);
            queues.prepares = prepares;
        }
        if mem::take(&mut shared.lock().release) {
            engine.release();
            continue;
        }
        let Some(at) = session_to_work_on(&sessions) else {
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
            queues.sessions.is_empty() && !queues.prepared_for_a_session
        };
        session.link.send(SpeechEvent::Ended { complete });
        if idle {
            engine.release();
        }
    }
}

fn session_to_work_on(sessions: &[Session]) -> Option<usize> {
    let expired = sessions
        .iter()
        .position(|session| session.link.check().is_err());
    let oldest = || sessions.first()?.has_work().then_some(0);
    expired.or_else(oldest)
}

impl Queues {
    fn hand_over(&mut self, sessions: &mut Vec<Session>) {
        for queue in &mut self.sessions {
            sessions.extend(queue.not_taken_over.take());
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
                    && queue
                        .cutoff
                        .is_some_and(|cutoff| queue.offered_to >= cutoff);
                if input.ending {
                    let left_out = queue
                        .left_out_from
                        .take()
                        .map(|from| (from, queue.offered_to));
                    input.left_out_before_cutoff = input.left_out_before_cutoff.or(left_out);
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
        self.link.said_works.get().is_none()
            || self.inputs.iter().all(|input| input.ended)
            || self.input_that_waits_longest().is_some()
            || self.next_partial().is_some()
    }

    fn next_input(&self) -> Option<usize> {
        let longest = self.input_that_waits_longest()?;
        let input = &self.inputs[longest];
        let lacks_sound_of_the_mac =
            |echo: &EchoCanceller| input.cleans && !echo.has_played_until(input.end_position(echo));
        if self.echo.as_ref().is_some_and(lacks_sound_of_the_mac) {
            let other = (self.inputs.iter())
                .position(|other| !other.cleans && !other.ended && !other.audio.batches.is_empty());
            return other.or(Some(longest));
        }
        Some(longest)
    }

    fn input_that_waits_longest(&self) -> Option<usize> {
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

    fn next_partial(&self) -> Option<usize> {
        let stopped = self.link.deadline.get().is_some();
        if stopped {
            return None;
        }
        (0..self.inputs.len())
            .filter_map(|i| Some((self.inputs[i].partial_due()?, i)))
            .max()
            .map(|(_, i)| i)
    }

    fn work(&mut self, engine: &mut Supervisor<impl Engine>) -> Result<(), Expired> {
        self.link.check()?;
        let is_new = self.link.said_works.get().is_none();
        if is_new {
            engine.retry_at = None;
            let works = engine.load();
            self.link.check()?;
            self.link.say_works(works);
        } else if let Some(i) = self.next_input() {
            let (input, echo) = (&mut self.inputs[i], &mut self.echo);
            input.hear(engine, &self.link, echo)?;
            if input.ending {
                input.finish_at_cutoff(engine, &self.link, echo)?;
            }
        } else if let Some(i) = self.next_partial() {
            self.inputs[i].partial(engine, &self.link)?;
        }
        Ok(())
    }
}

fn detector_of_its_own(generation: Generation, source: Source) -> u32 {
    generation.0 as u32 * 2 + source as u32
}

impl Input {
    fn new(generation: Generation, source: Source, rate: u32, cleans: bool) -> Self {
        Self {
            source,
            detector: detector_of_its_own(generation, source),
            rate,
            audio: Audio::default(),
            ending: false,
            left_out_before_cutoff: None,
            ended: false,
            cleans,
            resampler: Resampler::new(rate, RATE),
            resampled: Vec::new(),
            run_start: 0,
            run_position: 0,
            run_end: None,
            run_frames: 0,
            fills: VecDeque::new(),
            forgotten_silence: 0,
            samples: Vec::new(),
            samples_from: 0,
            cleaned: Cleaned::default(),
            judged: 0,
            settled_to: 0,
            detector_is_fresh: true,
            loud: 0,
            quiet: 0,
            open: None,
            segments: 0,
            not_judged: None,
        }
    }

    fn accepted_frame(&self, position: usize) -> u64 {
        let at = position as u64 * u64::from(self.rate) / u64::from(RATE);
        let silence = |fill: &Fill| at.saturating_sub(fill.at).min(fill.frames);
        let silence = self.forgotten_silence + self.fills.iter().map(silence).sum::<u64>();
        let frame = self.run_start + at - silence;
        frame.min(self.run_end.unwrap_or(frame))
    }

    fn fill_short_loss(&mut self, lost: Duration) -> bool {
        let rate = u128::from(self.rate);
        let frames = |time: Duration| (time.as_nanos() * rate / 1_000_000_000) as u64;
        let second = u64::from(self.rate);
        let near = self
            .fills
            .iter()
            .filter(|fill| self.run_frames - fill.at < second);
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
            (self.resampler).push(&silence[..count], &mut self.resampled);
            left -= count;
        }
        self.fills.push_back(Fill {
            at: self.run_frames,
            frames: lost,
        });
        self.run_frames += lost;
        true
    }

    fn forget_unreachable_fills(&mut self) {
        let samples_from = self.samples_from as u64 * u64::from(self.rate) / u64::from(RATE);
        while let Some(fill) = self.fills.front()
            && fill.at + fill.frames <= samples_from
            && self.run_frames - fill.at >= u64::from(self.rate)
        {
            self.forgotten_silence += fill.frames;
            self.fills.pop_front();
        }
    }

    fn arrived(&self) -> usize {
        self.samples_from + self.samples.len()
    }

    fn end_position(&self, echo: &EchoCanceller) -> i64 {
        match self.audio.batches.last() {
            Some(batch) => {
                let length = batch.frames as u64 * u64::from(RATE) / u64::from(self.rate);
                position_of(batch.start_ns) + length as i64
            }
            None => self.run_position + (self.arrived() + echo.waiting()) as i64,
        }
    }

    fn take_resampled(&mut self, echo: &mut Option<EchoCanceller>) {
        let position = self.run_position + self.arrived() as i64;
        match echo {
            Some(echo) if self.cleans => {
                let position = position + echo.waiting() as i64;
                echo.clean(position, &self.resampled, &mut self.cleaned);
                self.samples.append(&mut self.cleaned.for_words);
            }
            Some(echo) => echo.play(position, &self.resampled),
            None => {}
        }
        if !self.cleans {
            self.samples.extend_from_slice(&self.resampled);
        }
        self.resampled.clear();
    }

    fn hear(
        &mut self,
        engine: &mut Supervisor<impl Engine>,
        link: &Link,
        echo: &mut Option<EchoCanceller>,
    ) -> Result<(), Expired> {
        let mut audio = mem::take(&mut self.audio);
        let mut waiting = audio.samples.as_slice();
        for batch in audio.batches.drain(..) {
            let (samples, rest) = waiting.split_at(batch.frames);
            waiting = rest;
            if self.run_end != Some(batch.frame) || !self.fill_short_loss(batch.lost_before) {
                self.end_run(engine, link, echo)?;
                if let Some(from) = batch.left_out_from {
                    self.report(link, from, batch.frame, SpeechGap::QueueFull);
                }
                self.run_start = batch.frame;
            }
            self.run_end = Some(batch.frame + batch.frames as u64);
            let run_length = self.run_frames * u64::from(RATE) / u64::from(self.rate);
            self.run_position = position_of(batch.start_ns) - run_length as i64;
            self.run_frames += batch.frames as u64;
            self.resampler.push(samples, &mut self.resampled);
            self.take_resampled(echo);
        }
        audio.samples.clear();
        let buffers_for_the_next_swap = audio;
        self.audio = buffers_for_the_next_swap;
        self.judge(engine, link)
    }

    fn finish_at_cutoff(
        &mut self,
        engine: &mut Supervisor<impl Engine>,
        link: &Link,
        echo: &mut Option<EchoCanceller>,
    ) -> Result<(), Expired> {
        self.end_run(engine, link, echo)?;
        if let Some((from, to)) = self.left_out_before_cutoff.take() {
            self.report(link, from, to, SpeechGap::QueueFull);
        }
        self.ended = true;
        Ok(())
    }

    fn end_run(
        &mut self,
        engine: &mut Supervisor<impl Engine>,
        link: &Link,
        echo: &mut Option<EchoCanceller>,
    ) -> Result<(), Expired> {
        let Some(end) = self.run_end else {
            return Ok(());
        };
        self.resampler.finish(&mut self.resampled);
        self.take_resampled(echo);
        if let Some(echo) = echo
            && self.cleans
        {
            echo.finish(&mut self.cleaned);
            self.samples.append(&mut self.cleaned.for_words);
        }
        self.judge(engine, link)?;
        if self.open.is_some() {
            self.close_with_final(self.arrived(), engine, link)?;
        }
        self.report_not_judged(link);
        link.send(SpeechEvent::Heard {
            source: self.source,
            through_frame: end,
        });
        self.resampler.reset();
        self.samples.clear();
        self.cleaned.for_detector.clear();
        self.fills.clear();
        (self.run_frames, self.forgotten_silence) = (0, 0);
        (self.samples_from, self.judged, self.settled_to) = (0, 0, 0);
        (self.loud, self.quiet, self.detector_is_fresh) = (0, 0, true);
        Ok(())
    }

    fn judge(&mut self, engine: &mut Supervisor<impl Engine>, link: &Link) -> Result<(), Expired> {
        let frames = (self.arrived() - self.judged) / DETECTOR_FRAME;
        if frames == 0 {
            return Ok(());
        }
        let audio = if self.cleans {
            &self.cleaned.for_detector[..]
        } else {
            &self.samples[self.judged - self.samples_from..]
        };
        let audio = &audio[..frames * DETECTOR_FRAME];
        let (first, detector, detector_is_fresh) =
            (self.judged, self.detector, self.detector_is_fresh);
        match engine.call(link, Task::Detect, |engine, limit| {
            engine.detect(detector, detector_is_fresh, audio, limit)
        })? {
            Ok(probabilities) => {
                self.detector_is_fresh = false;
                self.report_not_judged(link);
                for probability in probabilities {
                    self.judged += DETECTOR_FRAME;
                    self.apply_to_frame_before_judged(probability, engine, link)?;
                }
            }
            Err(reason) => {
                if self.open.is_some() {
                    self.close_with_final(first, engine, link)?;
                }
                let speech_too_short_for_a_segment = self.loud * DETECTOR_FRAME;
                let start = (first - speech_too_short_for_a_segment).max(self.settled_to);
                self.judged += frames * DETECTOR_FRAME;
                self.settled_to = self.judged;
                (self.loud, self.detector_is_fresh) = (0, true);
                let from = self.accepted_frame(start);
                let to = self.accepted_frame(self.judged);
                self.extend_not_judged(link, from, to, reason);
            }
        }
        if self.cleans {
            (self.cleaned.for_detector).drain(..frames * DETECTOR_FRAME);
        }
        let needed = match &self.open {
            Some(open) => open.start,
            None => self.earliest_start_of_a_segment(),
        };
        if self.open.is_none() && self.not_judged.is_none() {
            link.send(SpeechEvent::Heard {
                source: self.source,
                through_frame: self.accepted_frame(needed),
            });
        }
        self.samples.drain(..needed - self.samples_from);
        self.samples_from = needed;
        self.forget_unreachable_fills();
        Ok(())
    }

    fn earliest_start_of_a_segment(&self) -> usize {
        let preroll = if self.cleans {
            PREROLL_OF_A_VOICE_THAT_ECHO_CAN_HIDE
        } else {
            PREROLL
        };
        self.judged
            .saturating_sub(preroll + FRAMES_TO_START * DETECTOR_FRAME)
            .max(self.settled_to)
    }

    fn apply_to_frame_before_judged(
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
                let start = self.earliest_start_of_a_segment();
                let spoken = (self.judged - FRAMES_TO_START * DETECTOR_FRAME, self.judged);
                self.open_segment(link, start, spoken, self.judged, AUDIO_BEFORE_FIRST_PARTIAL);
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
        open.pause_is_unread = match self.quiet {
            0 => false,
            FRAMES_TO_READ => true,
            _ => open.pause_is_unread,
        };
        if probability >= SPEECH {
            open.last_sure = self.judged;
        }
        if self.quiet >= FRAMES_TO_END {
            self.close_with_final(self.judged, engine, link)?;
            self.loud = 0;
        } else if self.judged - open.start >= LONGEST_SEGMENT {
            self.cut_at_the_quietest_moment(engine, link)?;
        }
        Ok(())
    }

    fn open_segment(
        &mut self,
        link: &Link,
        start: usize,
        spoken: (usize, usize),
        last_sure: usize,
        audio_before_next_partial: usize,
    ) {
        self.open = Some(Open {
            segment: self.segments,
            start,
            spoken,
            last_sure,
            revision: 0,
            text: UserText::default(),
            language: None,
            read_to: start,
            audio_before_next_partial: Some(audio_before_next_partial),
            pause_is_unread: false,
        });
        link.send(SpeechEvent::Opened {
            source: self.source,
            segment: self.segments,
            start_frame: self.accepted_frame(start),
        });
        self.segments += 1;
    }

    fn cut_at_the_quietest_moment(
        &mut self,
        engine: &mut Supervisor<impl Engine>,
        link: &Link,
    ) -> Result<(), Expired> {
        let Some(open) = &self.open else {
            return Ok(());
        };
        let (last_sure, last) = (open.last_sure, open.spoken.1);
        let has_sure_speech = last_sure > open.start;
        let at = if has_sure_speech {
            self.quietest_moment()
        } else {
            self.judged
        };
        self.close_with_final(at, engine, link)?;
        self.loud = 0;
        link.send(SpeechEvent::Heard {
            source: self.source,
            through_frame: self.accepted_frame(at),
        });
        if last > at {
            let next_partial_at_once = 0;
            self.open_segment(link, at, (at, last), last_sure, next_partial_at_once);
        }
        Ok(())
    }

    fn quietest_moment(&self) -> usize {
        let from = self.judged - CUT_WITHIN;
        let audio = &self.samples[from - self.samples_from..self.judged - self.samples_from];
        let level = |at: usize| audio[at..at + CUT_QUIET].iter().map(|x| x * x).sum::<f32>();
        let quietest = (0..=CUT_WITHIN - CUT_QUIET)
            .step_by(CUT_STEP)
            .map(|at| (at, level(at)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let middle = |at| from + at + CUT_QUIET / 2;
        quietest.map_or(self.judged, |(at, _)| middle(at))
    }

    fn close_with_final(
        &mut self,
        end: usize,
        engine: &mut Supervisor<impl Engine>,
        link: &Link,
    ) -> Result<(), Expired> {
        let Some(open) = &self.open else {
            return Ok(());
        };
        let result = if open.text_has_every_word() && end >= open.spoken.1 {
            link.check()?;
            Ok(Words {
                text: open.text.clone(),
                language: open.language.clone(),
                times: Vec::new(),
            })
        } else {
            let audio = &self.samples[open.start - self.samples_from..end - self.samples_from];
            engine.call(link, Task::Transcribe, |engine, limit| {
                engine.transcribe(audio, link.language.as_deref(), limit)
            })?
        };
        let (segment, revision) = (open.segment, open.revision + 1);
        let (text, language) = match result {
            Ok(words) => (words.text, words.language),
            Err(reason) => {
                let (from, to) = open.spoken;
                let from = self.accepted_frame(from);
                let to = self.accepted_frame(to.min(end));
                self.report(link, from, to, reason);
                (UserText::default(), None)
            }
        };
        link.send(SpeechEvent::Revised {
            source: self.source,
            segment,
            revision,
            end_frame: self.accepted_frame(end),
            text,
            language,
            is_final: true,
            at_pause: false,
        });
        self.open = None;
        self.settled_to = end;
        Ok(())
    }

    fn partial_due(&self) -> Option<(bool, usize)> {
        let open = self.open.as_ref()?;
        let new = self.arrived() - open.read_to;
        (new >= open.audio_before_next_partial? || open.pause_is_unread)
            .then_some((open.pause_is_unread, new))
    }

    fn partial(
        &mut self,
        engine: &mut Supervisor<impl Engine>,
        link: &Link,
    ) -> Result<(), Expired> {
        let arrived = self.arrived();
        let end_frame = self.accepted_frame(arrived);
        let Some(open) = &mut self.open else {
            return Ok(());
        };
        let at_pause = mem::take(&mut open.pause_is_unread);
        let task = if at_pause {
            Task::TranscribeAtPause
        } else {
            Task::Transcribe
        };
        let audio = &self.samples[open.start - self.samples_from..];
        let began = Instant::now();
        let result = engine.call(link, task, |engine, limit| {
            engine.transcribe(audio, link.language.as_deref(), limit)
        })?;
        open.read_to = arrived;
        open.audio_before_next_partial =
            (result.is_ok()).then(|| audio_between_partials(began.elapsed()));
        let Ok(words) = result else {
            return Ok(());
        };
        if let Some((text, end)) = end_of_finished_sentences(&words) {
            let end = open.start + end;
            let time_makes_sense = (open.start + 1..=self.judged).contains(&end);
            if time_makes_sense {
                self.settle_finished_sentences(&words, text, end, at_pause, link);
                return Ok(());
            }
        }
        if words.text != open.text || at_pause && !words.text.as_str().is_empty() {
            open.revision += 1;
            (open.text, open.language) = (words.text, words.language);
            link.send(open.partial(self.source, end_frame, at_pause));
        }
        Ok(())
    }

    fn settle_finished_sentences(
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
        let end_frame = self.accepted_frame(end);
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
        self.settled_to = end;
        link.send(SpeechEvent::Heard {
            source: self.source,
            through_frame: end_frame,
        });
        let spoken = (end, before.spoken.1.max(end));
        self.open_segment(link, end, spoken, before.last_sure, 0);
        let read_to_frame = self.accepted_frame(before.read_to);
        if let Some(open) = &mut self.open {
            (open.read_to, open.audio_before_next_partial) =
                (before.read_to, before.audio_before_next_partial);
            open.revision = 1;
            (open.text, open.language) = (rest.into(), words.language.clone());
            link.send(open.partial(self.source, read_to_frame, at_pause));
        }
    }

    fn report(&self, link: &Link, start_frame: u64, end_frame: u64, reason: SpeechGap) {
        let only_silence_for_a_loss = start_frame == end_frame;
        if only_silence_for_a_loss {
            return;
        }
        link.send(SpeechEvent::Gap {
            source: self.source,
            start_frame,
            end_frame,
            reason,
        });
    }

    fn extend_not_judged(&mut self, link: &Link, from: u64, to: u64, reason: SpeechGap) {
        match &mut self.not_judged {
            Some((_, end, _)) if *end == from => *end = to,
            _ => {
                self.report_not_judged(link);
                self.not_judged = Some((from, to, reason));
            }
        }
    }

    fn report_not_judged(&mut self, link: &Link) {
        if let Some((from, to, reason)) = self.not_judged.take() {
            self.report(link, from, to, reason);
        }
    }
}

fn position_of(ns: i64) -> i64 {
    (i128::from(ns) * i128::from(RATE) / 1_000_000_000) as i64
}

fn end_of_finished_sentences(words: &Words) -> Option<(usize, usize)> {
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

fn audio_between_partials(cost: Duration) -> usize {
    LEAST_AUDIO_BETWEEN_PARTIALS.max((4.0 * cost.as_secs_f64() * f64::from(RATE)) as usize)
}

#[cfg(test)]
mod tests;
