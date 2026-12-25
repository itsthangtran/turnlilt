//! The session thread: owns the inputs, the timers and the reader of the audio rings.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};
use std::mem;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use super::saver::{Done, End, Finalize, Job, Part};
use super::{NO_LEVEL, Shared, nanos};
use crate::audio::{CaptureInput, Consumer, InputEvent, InputProblem};
use crate::lock;
use crate::session::{
    Blocker, Cutoff, Destination, Effect, Event, Generation, Inputs, OperationId, Phase, SessionId,
    Source,
};
use crate::store::{KeepAudio, Overflow};

/// How often the rings are read and the microphone level changes while recording.
const TICK: Duration = Duration::from_millis(50);
/// How often accepted frames are committed.
const COMMIT_INTERVAL: Duration = Duration::from_secs(1);
/// How many seconds of samples may wait in memory for the store. More wait in the ring.
const WAITING_SECONDS: usize = 2;
const EXPIRY_INTERVAL: Duration = Duration::from_secs(60 * 60);

pub(crate) enum Work {
    Effect(Effect),
    Input(Owner, InputEvent),
    Done(Done),
    /// The Mac woke, or a clock moved.
    Woke,
    End,
}

/// Who asked an input for its answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Owner {
    Session(Generation, Source),
    /// An input that is only checked for a switch.
    Destination(OperationId, Source),
}

/// A check of the selected inputs, one after the other, so that only one prompt shows at a time.
struct Check {
    operation: OperationId,
    waiting: Vec<Source>,
    /// The input of a destination that is being checked.
    input: Option<Box<dyn CaptureInput>>,
}

struct Input {
    device: Box<dyn CaptureInput>,
    open: Option<OperationId>,
    close: Option<OperationId>,
    /// From the answer until recording begins.
    ring: Option<(Consumer, u32)>,
}

struct Recording {
    generation: Generation,
    session: SessionId,
    /// When the session clock was zero.
    began: u64,
    keeps_audio: bool,
    tracks: Vec<Track>,
    last_commit: u64,
    /// The store has not answered the last commit yet.
    committing: bool,
    /// Capture has ended. Commit the rest without waiting for the interval.
    draining: bool,
    /// Not sent to the store yet.
    end: Option<End>,
}

/// One source of the running session.
struct Track {
    consumer: Consumer,
    rate: u32,
    part: Part,
    committed: u64,
    /// What was dropped before the cutoff is in the part.
    ended: bool,
    /// The input ended by itself at this cutoff, and the store does not know yet.
    lost: Option<Cutoff>,
}

pub(crate) struct Recorder {
    shared: Arc<Shared>,
    jobs: Sender<Job>,
    timers: BinaryHeap<Reverse<(u64, OperationId)>>,
    inputs: BTreeMap<(Generation, Source), Input>,
    check: Option<(Generation, Check)>,
    destination: Option<Check>,
    keeps_audio: bool,
    recording: Option<Recording>,
    next_expiry: u64,
    samples: Vec<f32>,
}

impl Recorder {
    pub(crate) fn new(shared: Arc<Shared>, jobs: Sender<Job>) -> Self {
        let now = shared.platform.now();
        Self {
            shared,
            jobs,
            timers: BinaryHeap::new(),
            inputs: BTreeMap::new(),
            check: None,
            destination: None,
            keeps_audio: false,
            recording: None,
            next_expiry: now, // at launch
            samples: Vec::new(),
        }
    }

    pub(crate) fn run(mut self, work: &Receiver<Work>) {
        loop {
            match work.recv_timeout(self.pause()) {
                Ok(Work::End) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(Work::Effect(effect)) => self.perform(effect),
                Ok(Work::Input(owner, event)) => self.input_event(owner, event),
                Ok(Work::Done(done)) => self.done(done),
                Ok(Work::Woke) => self.next_expiry = self.shared.platform.now(),
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.pass_time();
            self.read();
            if self.shared.state().meeting.phase == Phase::Idle {
                self.release_unopened();
            }
        }
    }

    /// Until the next deadline, expiry or tick.
    fn pause(&self) -> Duration {
        let deadline = self.timers.peek().map(|Reverse((at, _))| *at);
        let next = deadline.map_or(self.next_expiry, |at| at.min(self.next_expiry));
        let pause = Duration::from_nanos(next.saturating_sub(self.shared.platform.now()));
        if self.recording.is_some() {
            pause.min(TICK)
        } else {
            pause
        }
    }

    fn pass_time(&mut self) {
        let now = self.shared.platform.now();
        while let Some(Reverse((at, operation))) = self.timers.peek().copied()
            && at <= now
        {
            self.timers.pop();
            self.shared.apply(Event::Deadline { operation });
        }
        if self.next_expiry <= now {
            self.next_expiry = now + nanos(EXPIRY_INTERVAL);
            self.send(Job::Expire);
        }
    }

    fn send(&self, job: Job) {
        // The store thread ends after this one.
        let _ = self.jobs.send(job);
    }

    fn perform(&mut self, effect: Effect) {
        match effect {
            Effect::CheckInputs {
                operation,
                generation,
                inputs,
            } => {
                self.release_unopened();
                self.check = Some((generation, Check::new(operation, inputs)));
                self.check_next();
            }
            Effect::OpenInput {
                operation,
                generation,
                source,
            } => {
                if let Some(input) = self.inputs.get_mut(&(generation, source)) {
                    input.open = Some(operation);
                    input.device.open();
                }
            }
            Effect::CloseInput {
                operation,
                generation,
                source,
            } => {
                if let Some(input) = self.inputs.get_mut(&(generation, source)) {
                    input.close = Some(operation);
                    input.device.close();
                }
            }
            Effect::CheckDestination {
                operation,
                destination: Destination { setup, .. },
            } => {
                self.destination = Some(Check::new(operation, setup.inputs));
                self.check_next_of_destination();
            }
            Effect::SetDeadline { operation, after } => {
                let at = self.shared.platform.now() + nanos(after);
                self.timers.push(Reverse((at, operation)));
            }
            Effect::Prepare {
                operation,
                generation,
                note,
                switched,
                setup,
            } => self.send(Job::Prepare {
                operation,
                generation,
                note,
                switched,
                setup,
                at: self.shared.platform.wall(),
            }),
            Effect::Discard { session } => self.send(Job::Discard { session }),
            Effect::RecordingStarted {
                generation,
                session,
                at,
                ..
            } => self.begin(generation, session, at),
            Effect::InputLost { cutoff, .. } => {
                if let Some(recording) = &mut self.recording
                    && let Some(track) = recording.track(cutoff.source)
                {
                    track.lost = Some(cutoff);
                }
            }
            Effect::Drain {
                cutoffs,
                ended_at,
                reason,
                ..
            } => {
                if let Some(recording) = &mut self.recording {
                    recording.draining = true;
                    recording.end = Some(End {
                        cutoffs,
                        at: ended_at,
                        reason,
                    });
                }
            }
            Effect::Finalize {
                operation,
                generation,
                session,
                complete,
                cutoffs,
                ended_at,
                reason,
            } => {
                let mut tails = Vec::new();
                if let Some(mut recording) = self.recording.take() {
                    self.shared.set_level(NO_LEVEL);
                    for track in &mut recording.tracks {
                        if let Some(cutoff) = track.lost.take() {
                            self.send(end_input(generation, session, cutoff, &track.part));
                        }
                    }
                    let only_gaps = |track: &Track| {
                        track.part.frame == track.committed && !track.part.overflows.is_empty()
                    };
                    let tracks = recording.tracks.into_iter().filter(only_gaps);
                    tails.extend(tracks.map(|track| track.part));
                }
                self.send(Job::Finalize(Finalize {
                    operation,
                    session,
                    complete,
                    end: End {
                        cutoffs,
                        at: ended_at,
                        reason,
                    },
                    tails,
                }));
            }
            // Performed where the event was applied.
            Effect::EndCommits { .. }
            | Effect::Panel(_)
            | Effect::Publish(_)
            | Effect::ReadyToQuit => {}
        }
    }

    // Inputs

    fn create(&self, owner: Owner) -> Box<dyn CaptureInput> {
        let (Owner::Session(_, source) | Owner::Destination(_, source)) = owner;
        let work = self.shared.work.clone();
        let report = move |event| {
            // Dropping what it carries is right once nobody listens.
            let _ = work.send(Work::Input(owner, event));
        };
        self.shared.platform.input(source, Box::new(report))
    }

    /// Drops the inputs of an attempt that ended before it opened any, and its check.
    fn release_unopened(&mut self) {
        self.check = None;
        self.inputs.retain(|_, input| input.open.is_some());
    }

    fn check_next(&mut self) {
        let Some((generation, check)) = &mut self.check else {
            return;
        };
        let (generation, operation) = (*generation, check.operation);
        let Some(source) = check.waiting.pop() else {
            self.check = None;
            let result = Ok(());
            return self
                .shared
                .apply(Event::InputsChecked { operation, result });
        };
        let mut device = self.create(Owner::Session(generation, source));
        device.check();
        let input = Input {
            device,
            open: None,
            close: None,
            ring: None,
        };
        self.inputs.insert((generation, source), input);
    }

    fn check_next_of_destination(&mut self) {
        let Some(check) = &mut self.destination else {
            return;
        };
        let operation = check.operation;
        let Some(source) = check.waiting.pop() else {
            self.destination = None;
            let result = Ok(());
            return self
                .shared
                .apply(Event::DestinationChecked { operation, result });
        };
        let mut device = self.create(Owner::Destination(operation, source));
        device.check();
        if let Some(check) = &mut self.destination {
            check.input = Some(device);
        }
    }

    fn input_event(&mut self, owner: Owner, event: InputEvent) {
        let (generation, source) = match owner {
            Owner::Session(generation, source) => (generation, source),
            Owner::Destination(operation, source) => {
                if let InputEvent::Checked(result) = event
                    && self
                        .destination
                        .as_ref()
                        .is_some_and(|check| check.operation == operation)
                {
                    let Err(problem) = result else {
                        return self.check_next_of_destination();
                    };
                    self.destination = None;
                    let result = Err(blocker(problem, source));
                    self.shared
                        .apply(Event::DestinationChecked { operation, result });
                }
                return;
            }
        };
        let key = (generation, source);
        match event {
            InputEvent::Checked(result) => {
                if let Some((current, check)) = &self.check
                    && *current == generation
                {
                    let Err(problem) = result else {
                        return self.check_next();
                    };
                    let operation = check.operation;
                    self.check = None;
                    let result = Err(blocker(problem, source));
                    self.shared
                        .apply(Event::InputsChecked { operation, result });
                }
            }
            InputEvent::Opened {
                rate,
                consumer,
                gate,
            } => {
                if let Some(input) = self.inputs.get_mut(&key)
                    && let Some(operation) = input.open
                {
                    input.ring = Some((consumer, rate));
                    lock(&self.shared.machine).gates.gates.insert(key, gate);
                    let opened = true;
                    self.shared.apply(Event::OpenAnswered { operation, opened });
                }
            }
            InputEvent::NotOpened(_) => {
                if let Some(input) = self.inputs.remove(&key)
                    && let Some(operation) = input.open
                {
                    let opened = false;
                    self.shared.apply(Event::OpenAnswered { operation, opened });
                }
            }
            InputEvent::Ended(_) => self.shared.apply(Event::InputEnded { generation, source }),
            InputEvent::Closed { .. } => {
                if let Some(input) = self.inputs.remove(&key) {
                    // One that opened too late never had its gate opened or closed.
                    lock(&self.shared.machine).gates.gates.remove(&key);
                    if let Some(operation) = input.close {
                        self.shared.apply(Event::Closed { operation });
                    }
                }
            }
        }
    }

    // The store

    fn done(&mut self, done: Done) {
        match done {
            Done::Prepared {
                operation,
                generation,
                result,
            } => {
                if generation == self.shared.state().meeting.generation {
                    let kept = result.is_ok_and(|(_, keep_audio)| keep_audio != KeepAudio::Off);
                    self.keeps_audio = kept;
                }
                let result = result.map(|(saved, _)| saved);
                self.shared.apply(Event::Prepared { operation, result });
            }
            Done::Committed { generation, parts } => {
                for part in parts {
                    let (source, through) = (part.source, part.frame);
                    if let Some(recording) = self.recording_of(generation) {
                        recording.committing = false;
                        if let Some(track) = recording.track(source) {
                            track.committed = through;
                            track.reuse(part.samples);
                        }
                    }
                    self.shared.apply(Event::Committed {
                        generation,
                        source,
                        through,
                    });
                }
            }
            Done::WriteFailed { generation } => {
                self.shared.apply(Event::WriteFailed { generation });
            }
            Done::Finalized {
                operation,
                result,
                length,
            } => self.shared.apply(Event::Finalized {
                operation,
                result,
                length,
            }),
        }
    }

    fn recording_of(&mut self, generation: Generation) -> Option<&mut Recording> {
        self.recording
            .as_mut()
            .filter(|recording| recording.generation == generation)
    }

    // Audio

    fn begin(&mut self, generation: Generation, session: SessionId, at: std::time::SystemTime) {
        let (_, began) = lock(&self.shared.machine).gates.began;
        let tracks: Vec<_> = Source::ALL
            .into_iter()
            .filter_map(|source| {
                let input = self.inputs.get_mut(&(generation, source))?;
                let (consumer, rate) = input.ring.take()?;
                Some(Track::new(source, consumer, rate))
            })
            .collect();
        self.send(Job::Begin {
            generation,
            session,
            opened: tracks.iter().map(|t| (t.part.source, t.rate)).collect(),
            at,
        });
        self.recording = Some(Recording {
            generation,
            session,
            began,
            keeps_audio: self.keeps_audio,
            tracks,
            last_commit: began,
            committing: false,
            draining: false,
            end: None,
        });
    }

    /// Reads what the inputs delivered and commits it when it is time.
    fn read(&mut self) {
        let Some(recording) = &mut self.recording else {
            return;
        };
        let mut level = None;
        for track in &mut recording.tracks {
            let loudest = track.read(recording.began, recording.keeps_audio, &mut self.samples);
            if track.part.source == Source::Microphone && !track.ended {
                level = loudest;
            } else if track.part.source == Source::Microphone {
                level = Some(NO_LEVEL);
            }
        }
        if recording.draining {
            level = Some(NO_LEVEL);
        }
        if let Some(level) = level {
            self.shared.set_level(level);
        }

        let (generation, session) = (recording.generation, recording.session);
        for track in &mut recording.tracks {
            if track.ended
                && let Some(cutoff) = track.lost.take()
            {
                let job = end_input(generation, session, cutoff, &track.part);
                let _ = self.jobs.send(job);
            }
        }
        // After every lost input, because those end while the session still records.
        if recording.tracks.iter().all(|track| track.lost.is_none())
            && let Some(end) = recording.end.take()
        {
            let _ = self.jobs.send(Job::Stop { session, end });
        }
        let now = self.shared.platform.now();
        let keeps_audio = recording.keeps_audio;
        let due = recording.draining
            || now.saturating_sub(recording.last_commit) >= nanos(COMMIT_INTERVAL)
            || recording.tracks.iter().any(Track::is_full);
        if recording.committing || !due {
            return;
        }
        let new = |track: &&mut Track| track.part.frame > track.committed;
        let parts: Vec<_> = recording
            .tracks
            .iter_mut()
            .filter(new)
            .map(|track| track.take(keeps_audio))
            .collect();
        if !parts.is_empty() {
            recording.committing = true;
            recording.last_commit = now;
            let _ = self.jobs.send(Job::Commit {
                generation,
                session,
                parts,
            });
        }
    }
}

impl Check {
    fn new(operation: OperationId, inputs: Inputs) -> Self {
        // Taken from the end, so the microphone comes first.
        let sources = Source::ALL.into_iter().rev();
        Self {
            operation,
            waiting: sources.filter(|source| inputs.contains(*source)).collect(),
            input: None,
        }
    }
}

impl Recording {
    fn track(&mut self, source: Source) -> Option<&mut Track> {
        let mut tracks = self.tracks.iter_mut();
        tracks.find(|track| track.part.source == source)
    }
}

impl Track {
    fn new(source: Source, consumer: Consumer, rate: u32) -> Self {
        Self {
            consumer,
            rate,
            part: Part {
                source,
                frame: 0,
                end_ns: 0,
                overflows: Vec::new(),
                samples: Vec::new(),
            },
            committed: 0,
            ended: false,
            lost: None,
        }
    }

    fn is_full(&self) -> bool {
        self.part.samples.len() >= self.rate as usize * WAITING_SECONDS
    }

    /// Moves batches from the ring into the part. Returns the loudest sample, if any arrived.
    fn read(&mut self, began: u64, keeps_audio: bool, samples: &mut Vec<f32>) -> Option<f32> {
        let mut loudest = None;
        while !self.is_full()
            && let Some(batch) = self.consumer.read(samples)
        {
            let start = batch.host_time.cast_signed() - began.cast_signed();
            if batch.gap.is_some() {
                self.gap(start);
            }
            self.part.frame += samples.len() as u64;
            self.part.end_ns = start + self.length(samples.len() as u64);
            if keeps_audio {
                self.part.samples.extend_from_slice(samples);
            }
            let peak = samples.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
            loudest = Some(loudest.unwrap_or(0.0_f32).max(peak).min(1.0));
        }
        if !self.ended
            && let Some(cutoff) = self.consumer.finished()
        {
            self.ended = true;
            if let Some(tail) = cutoff.tail {
                let end = self.part.end_ns + self.length(tail.end - tail.start);
                self.gap(end);
            }
        }
        loudest
    }

    /// Records that nothing was accepted from the end of the last frame until `end`.
    fn gap(&mut self, end: i64) {
        let (frame, start) = (self.part.frame, self.part.end_ns);
        self.part.overflows.push(Overflow {
            start_frame: frame,
            end_frame: frame,
            start_ns: start,
            end_ns: end.max(start),
        });
        self.part.end_ns = end.max(start);
    }

    /// The time that this many frames take, in nanoseconds.
    fn length(&self, frames: u64) -> i64 {
        let ns = u128::from(frames) * 1_000_000_000 / u128::from(self.rate);
        i64::try_from(ns).unwrap_or(i64::MAX)
    }

    /// Takes what is new since the last part.
    fn take(&mut self, keeps_audio: bool) -> Part {
        let next = Part {
            source: self.part.source,
            frame: self.part.frame,
            end_ns: self.part.end_ns,
            overflows: Vec::new(),
            samples: if keeps_audio {
                Vec::with_capacity(self.rate as usize * 3 / 2)
            } else {
                Vec::new()
            },
        };
        mem::replace(&mut self.part, next)
    }

    /// Keeps the memory of a committed part for the next one.
    fn reuse(&mut self, mut samples: Vec<f32>) {
        samples.clear();
        if self.part.samples.is_empty() && samples.capacity() > self.part.samples.capacity() {
            self.part.samples = samples;
        }
    }
}

fn end_input(generation: Generation, session: SessionId, cutoff: Cutoff, part: &Part) -> Job {
    Job::EndInput {
        generation,
        session,
        cutoff,
        session_ns: part.end_ns,
    }
}

fn blocker(problem: InputProblem, source: Source) -> Blocker {
    match problem {
        InputProblem::Denied => Blocker::PermissionDenied { source },
        InputProblem::NotConnected => Blocker::NotConnected { source },
        InputProblem::Unsupported => Blocker::Unsupported { source },
        InputProblem::Failed => Blocker::DidNotOpen { source },
    }
}
