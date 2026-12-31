//! The session thread: owns the inputs, the timers and the reader of the audio rings.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};
use std::mem;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, SystemTime};

use super::saver::{Done, End, Finalize, Job, Part};
use super::words::Words;
use super::{NO_LEVEL, Shared, nanos};
use crate::audio::{CaptureInput, Consumer, EndCause, InputEvent};
use crate::captions::WholeTranslation;
use crate::lock;
use crate::session::{
    Access, Blocker, Cutoff, Destination, Effect, Event, Generation, Inputs, OperationId, Phase,
    SessionId, Source,
};
use crate::speech::{SpeechEvent, SpeechState};
use crate::store::{KeepAudio, LossCause, Overflow};

/// How often the rings are read and the microphone level changes while recording.
const TICK: Duration = Duration::from_millis(50);
/// How often changed words are shown while they come in.
const WORDS_INTERVAL: Duration = Duration::from_millis(250);
/// How often accepted frames are committed, and the words that are final.
const COMMIT_INTERVAL: Duration = Duration::from_secs(1);
/// How many seconds of samples may wait in memory for the store. More wait in the ring.
const WAITING_SECONDS: usize = 2;
/// How long an input that is away must be silent before the user is told. One that comes back faster
/// leaves only a gap.
const AWAY_AFTER_NS: i64 = 1_000_000_000;
const EXPIRY_INTERVAL: Duration = Duration::from_secs(60 * 60);
/// How long the speech engine stays loaded after an offer or attempt that recorded nothing. The next
/// one often follows at once.
pub(super) const ENGINE_REST: Duration = Duration::from_secs(60);

pub(crate) enum Work {
    Effect(Effect),
    Input(Owner, InputEvent),
    Speech(Generation, SpeechEvent),
    /// Whether the engine works, as the answer to the `prepare` with this number.
    Prepared(u64, bool),
    /// A meeting is offered to the user, or not any more.
    Offered(bool),
    Done(Done),
    /// Nothing prepares or records any more.
    Idle,
    /// The Mac woke, or a clock moved.
    Woke,
    /// Vietnamese that was whole on the screen.
    Translations(Vec<WholeTranslation>),
    /// The store thread ended by a fault of its own.
    StoreBroke,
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
    /// Why it is away. While it records, the track knows it instead.
    away: Option<EndCause>,
}

struct Recording {
    generation: Generation,
    session: SessionId,
    /// When the session clock was zero.
    began: u64,
    keeps_audio: bool,
    tracks: Vec<Track>,
    words: Words,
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
    /// The input gave only zeros after this moment, because it was no longer allowed.
    allowed_until: Option<u64>,
    /// Why the input gives nothing for now.
    away: Option<EndCause>,
    /// The user was told that it is away.
    told: bool,
    /// The words end in an open gap, until the input is back.
    open_gap: bool,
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
    /// A meeting is offered to the user.
    offered: bool,
    /// The engine was told to load, and no session has begun since.
    prepared: bool,
    /// When the engine gives its memory back, unless a meeting is offered or started before.
    rest_at: Option<u64>,
    /// Counts the calls, so that an old answer does not count.
    prepares: u64,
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
            offered: false,
            prepared: false,
            rest_at: None,
            prepares: 0,
            next_expiry: now, // at launch
            samples: Vec::new(),
        }
    }

    /// Returns false if the store thread broke.
    pub(crate) fn run(&mut self, work: &Receiver<Work>) -> bool {
        loop {
            let mut next = match work.recv_timeout(self.pause()) {
                Err(RecvTimeoutError::Disconnected) => return true,
                received => received.ok(),
            };
            // An answer that came before a deadline counts, also when this thread is late.
            let now = self.shared.platform.now();
            while let Some(received) = next {
                match received {
                    Work::End => return true,
                    Work::StoreBroke => return false,
                    Work::Effect(effect) => self.perform(effect),
                    Work::Input(owner, event) => self.input_event(owner, event),
                    Work::Speech(generation, event) => self.hear(generation, event),
                    Work::Done(done) => self.done(done),
                    Work::Idle => {
                        self.release_unopened();
                        self.prepare_or_release();
                    }
                    Work::Prepared(prepare, works) if prepare == self.prepares => {
                        self.speech_works(works);
                    }
                    Work::Prepared(..) => {}
                    Work::Offered(offered) => {
                        self.offered = offered;
                        // It may work by now.
                        if offered && self.shared.state().speech == SpeechState::NotWorking {
                            self.prepared = false;
                        }
                        self.prepare_or_release();
                    }
                    Work::Woke => self.next_expiry = now,
                    Work::Translations(whole) => self.send(Job::Translations(whole)),
                }
                next = work.try_recv().ok();
            }
            self.pass_time(now);
            self.read(now);
            self.show_words();
        }
    }

    /// Closes every input by dropping it. Returns those that were asked to open.
    pub(crate) fn give_up(self) -> Vec<(Generation, Source)> {
        let opened = |(key, input): (_, Input)| input.open.map(|_| key);
        self.inputs.into_iter().filter_map(opened).collect()
    }

    /// Until the next deadline, expiry or tick.
    fn pause(&self) -> Duration {
        let deadline = self.timers.peek().map(|Reverse((at, _))| *at);
        let next = [deadline, self.rest_at].into_iter().flatten();
        let next = next.fold(self.next_expiry, u64::min);
        let pause = Duration::from_nanos(next.saturating_sub(self.shared.platform.now()));
        if self.recording.is_some() {
            pause.min(TICK)
        } else {
            pause
        }
    }

    fn pass_time(&mut self, now: u64) {
        while let Some(Reverse((at, operation))) = self.timers.peek().copied()
            && at <= now
        {
            self.timers.pop();
            self.shared.apply(Event::Deadline { operation });
        }
        if self.rest_at.is_some_and(|at| at <= now) {
            self.rest_at = None;
            self.prepared = false;
            if let Some(speech) = &self.shared.speech {
                speech.release();
            }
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
                self.prepare();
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
                note,
                switched,
                setup,
                ..
            } => self.send(Job::Prepare {
                operation,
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
                missing,
            } => self.begin(generation, session, at, &missing),
            Effect::InputLost { cutoff, .. } => {
                if let Some(recording) = &mut self.recording
                    && let Some(track) = recording.track(cutoff.source)
                {
                    track.lost = Some(cutoff);
                    track.away = None;
                }
            }
            Effect::Drain {
                generation,
                cutoffs,
                ended_at,
                reason,
                ..
            } => {
                let mut ended = false;
                if let Some(recording) = &mut self.recording {
                    recording.words.stop(&cutoffs, reason.speech_deadline());
                    ended = recording.words.ended;
                    recording.draining = true;
                    recording.end = Some(End {
                        cutoffs,
                        at: ended_at,
                        reason,
                    });
                }
                // The gates are closed, so this finds the last gap. The final save may come next.
                self.read(self.shared.platform.now());
                if ended {
                    self.shared.apply(Event::SpeechEnded { generation });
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
                let (mut tails, mut words) = (Vec::new(), Vec::new());
                if let Some(mut recording) = self.recording.take() {
                    self.shared.set_level(NO_LEVEL);
                    for track in &mut recording.tracks {
                        if let Some(cutoff) = track.lost.take() {
                            let gap = track.gap_from(cutoff, recording.began);
                            self.send(end_input(generation, session, cutoff, gap));
                        }
                    }
                    let committed = |track: &Track| (track.part.source, track.committed);
                    let committed: Vec<_> = recording.tracks.iter().map(committed).collect();
                    words = recording.words.last(&committed);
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
                    words,
                }));
            }
            Effect::EndWords { generation } => {
                if let Some(recording) = self.recording_of(generation) {
                    recording.words.close();
                }
            }
            // Performed where the event was applied.
            Effect::EndCommits { .. }
            | Effect::Panel(_)
            | Effect::Publish(_)
            | Effect::ReadyToQuit => {}
        }
    }

    // The engine

    fn prepare(&mut self) {
        let Some(speech) = &self.shared.speech else {
            return;
        };
        let ready = self.prepared && self.shared.state().speech == SpeechState::Ready;
        self.prepared = true;
        self.rest_at = None;
        self.prepares += 1;
        let (work, prepare) = (self.shared.work.clone(), self.prepares);
        speech.prepare(Box::new(move |works| {
            let _ = work.send(Work::Prepared(prepare, works));
        }));
        if !ready {
            self.show_speech(SpeechState::Loading);
        }
    }

    /// While nothing prepares or records, the engine is loaded only for an offered meeting. After a
    /// session it gives its memory back by itself.
    fn prepare_or_release(&mut self) {
        let state = self.shared.state();
        if state.meeting.phase != Phase::Idle {
            return;
        }
        if self.offered && state.meeting.can_start {
            self.rest_at = None;
            if !self.prepared {
                self.prepare();
            }
        } else if self.prepared && self.rest_at.is_none() {
            self.rest_at = Some(self.shared.platform.now() + nanos(ENGINE_REST));
        }
    }

    fn speech_works(&self, works: bool) {
        self.show_speech(if works {
            SpeechState::Ready
        } else {
            SpeechState::NotWorking
        });
    }

    fn show_speech(&self, speech: SpeechState) {
        if self.shared.state().speech != speech {
            self.shared.change(|state| state.speech = speech);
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
            away: None,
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
        // The current meeting still records, and the start of the next one checks again.
        device.look();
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
                    let result = Err(Blocker::new(problem, source));
                    self.shared
                        .apply(Event::DestinationChecked { operation, result });
                }
                return;
            }
        };
        let key = (generation, source);
        match event {
            InputEvent::NeedsAccess => self.shared.apply(Event::Access {
                generation,
                source,
                access: Access::Needed,
            }),
            InputEvent::Silent { since } => {
                let (now, wall) = (self.shared.platform.now(), self.shared.platform.wall());
                let since = since.and_then(|since| {
                    wall.checked_sub(Duration::from_nanos(now.saturating_sub(since)))
                });
                self.shared.apply(Event::Silent {
                    generation,
                    source,
                    since,
                });
            }
            InputEvent::Checked(result) => {
                if let Some((current, check)) = &self.check
                    && *current == generation
                {
                    let problem = match result {
                        Ok(access) => {
                            self.shared.apply(Event::Access {
                                generation,
                                source,
                                access: access.into(),
                            });
                            return self.check_next();
                        }
                        Err(problem) => problem,
                    };
                    let operation = check.operation;
                    self.check = None;
                    let result = Err(Blocker::new(problem, source));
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
                    let result = Ok(());
                    self.shared.apply(Event::OpenAnswered { operation, result });
                }
            }
            InputEvent::NotOpened(problem) => {
                if let Some(input) = self.inputs.remove(&key)
                    && let Some(operation) = input.open
                {
                    let result = Err(problem);
                    self.shared.apply(Event::OpenAnswered { operation, result });
                }
            }
            InputEvent::Away { cause } => {
                let mut told = false;
                if let Some(track) = self
                    .recording_of(generation)
                    .and_then(|recording| recording.track(source))
                {
                    track.away = cause;
                    told = track.told;
                    track.told &= cause.is_some();
                } else if let Some(input) = self.inputs.get_mut(&key) {
                    input.away = cause;
                }
                if told {
                    self.shared.apply(Event::InputAway {
                        generation,
                        source,
                        cause,
                    });
                }
            }
            InputEvent::Ended(cause) => {
                if let EndCause::AccessLost { since } = cause
                    && let Some(recording) = self.recording_of(generation)
                    && let Some(track) = recording.track(source)
                {
                    track.allowed_until = Some(since);
                }
                self.shared.apply(Event::InputEnded {
                    generation,
                    source,
                    cause,
                });
            }
            InputEvent::Closed { overloads } => {
                if let Some(input) = self.inputs.remove(&key) {
                    // One that opened too late never had its gate opened or closed.
                    lock(&self.shared.machine).gates.gates.remove(&key);
                    if let Some(operation) = input.close {
                        self.shared.apply(Event::Closed {
                            operation,
                            overloads,
                        });
                    }
                }
            }
        }
    }

    // The store

    fn done(&mut self, done: Done) {
        match done {
            Done::Prepared { operation, result } => {
                // The store answers in order, so that of the newest attempt comes last.
                self.keeps_audio = result.is_ok_and(|(_, keep_audio)| keep_audio != KeepAudio::Off);
                let result = result.map(|(saved, _)| saved);
                self.shared.apply(Event::Prepared { operation, result });
            }
            Done::Committed { generation, parts } => {
                if let Some(recording) = self.recording_of(generation) {
                    recording.committing = false;
                }
                for part in parts {
                    let (source, through) = (part.source, part.frame);
                    if let Some(recording) = self.recording_of(generation)
                        && let Some(track) = recording.track(source)
                    {
                        track.committed = through;
                        track.reuse(part.samples);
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
                audio,
                missing,
            } => self.shared.apply(Event::Finalized {
                operation,
                result,
                length,
                audio,
                missing,
            }),
        }
    }

    fn recording_of(&mut self, generation: Generation) -> Option<&mut Recording> {
        self.recording
            .as_mut()
            .filter(|recording| recording.generation == generation)
    }

    // Words

    fn hear(&mut self, generation: Generation, event: SpeechEvent) {
        let Some(recording) = self.recording_of(generation) else {
            return;
        };
        if let SpeechEvent::Engine { works } = event {
            return self.speech_works(works);
        }
        let draining = recording.draining;
        recording.words.hear(event);
        if recording.words.ended && draining {
            self.shared.apply(Event::SpeechEnded { generation });
        }
    }

    fn show_words(&mut self) {
        let now = self.shared.platform.now();
        if let Some(recording) = &mut self.recording
            && let Some(view) = recording.words.show(now, nanos(WORDS_INTERVAL))
        {
            // No outcome shows before this recording is gone.
            self.shared
                .change(|state| state.transcript = Some(Arc::new(view)));
        }
    }

    // Audio

    fn begin(
        &mut self,
        generation: Generation,
        session: SessionId,
        at: SystemTime,
        missing: &[Source],
    ) {
        let (_, began) = lock(&self.shared.machine).gates.began;
        let tracks: Vec<_> = Source::ALL
            .into_iter()
            .filter_map(|source| {
                let input = self.inputs.get_mut(&(generation, source))?;
                let (consumer, rate) = input.ring.take()?;
                let mut track = Track::new(source, consumer, rate);
                track.away = input.away.take();
                Some(track)
            })
            .collect();
        let opened: Vec<_> = tracks.iter().map(|t| (t.part.source, t.rate)).collect();
        let work = self.shared.work.clone();
        let sink = Box::new(move |event| {
            let _ = work.send(Work::Speech(generation, event));
        });
        let speech = self.shared.speech.clone();
        let words = Words::begin(speech, generation, &opened, missing, sink);
        self.prepared = false;
        self.send(Job::Begin {
            generation,
            session,
            opened,
            at,
        });
        self.recording = Some(Recording {
            generation,
            session,
            began,
            keeps_audio: self.keeps_audio,
            tracks,
            words,
            last_commit: began,
            committing: false,
            draining: false,
            end: None,
        });
    }

    /// Reads what the inputs delivered and commits it when it is time. `heard` is when this thread
    /// began to take its events, so an input that is away then may have said since that it is back.
    fn read(&mut self, heard: u64) {
        let Some(recording) = &mut self.recording else {
            return;
        };
        let now = self.shared.platform.now();
        let at = now.cast_signed() - recording.began.cast_signed();
        let heard = heard.cast_signed() - recording.began.cast_signed();
        let mut level = None;
        let mut away = Vec::new();
        for track in &mut recording.tracks {
            let loudest = track.read(
                recording.began,
                recording.keeps_audio,
                &mut self.samples,
                &mut recording.words,
            );
            if recording.draining {
                track.end_away(at);
            } else if track.tells_away(heard, &mut recording.words) {
                away.push((track.part.source, track.away));
            }
            if track.part.source == Source::Microphone && !track.ended && !track.told {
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
        for (source, cause) in away {
            self.shared.apply(Event::InputAway {
                generation,
                source,
                cause,
            });
        }
        for track in &mut recording.tracks {
            if track.ended
                && let Some(cutoff) = track.lost.take()
            {
                let gap = track.gap_from(cutoff, recording.began);
                recording.words.input_lost(cutoff, gap);
                let job = end_input(generation, session, cutoff, gap);
                let _ = self.jobs.send(job);
            }
        }
        // After every lost input, because those end while the session still records.
        if recording.tracks.iter().all(|track| track.lost.is_none())
            && let Some(end) = recording.end.take()
        {
            let _ = self.jobs.send(Job::Stop { session, end });
        }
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
        // Words may go as far as the audio that is stored right before them.
        let stored = |track: &Track| (track.part.source, track.part.frame);
        let stored: Vec<_> = recording.tracks.iter().map(stored).collect();
        let words = recording.words.unsaved(&stored);
        if !parts.is_empty() || !words.is_empty() {
            recording.committing = true;
            recording.last_commit = now;
            let _ = self.jobs.send(Job::Commit {
                generation,
                session,
                parts,
                words,
            });
        }
    }
}

/// After a fault: takes the indicator off once every input has said that it is closed.
pub(crate) fn wait_for_closed(
    shared: &Shared,
    mut open: Vec<(Generation, Source)>,
    work: &Receiver<Work>,
) {
    while !open.is_empty()
        && let Ok(received) = work.recv()
    {
        match received {
            Work::End => return,
            Work::Input(
                Owner::Session(generation, source),
                InputEvent::Closed { .. } | InputEvent::NotOpened(_),
            ) => {
                open.retain(|key| *key != (generation, source));
                if open.is_empty() {
                    shared.change(|state| {
                        state.meeting.revision += 1;
                        state.meeting.indicator = false;
                    });
                }
            }
            _ => {}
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
            allowed_until: None,
            away: None,
            told: false,
            open_gap: false,
        }
    }

    fn is_full(&self) -> bool {
        self.part.samples.len() >= self.rate as usize * WAITING_SECONDS
    }

    /// Moves batches from the ring into the part. Returns the loudest sample, if any arrived.
    fn read(
        &mut self,
        began: u64,
        keeps_audio: bool,
        samples: &mut Vec<f32>,
        words: &mut Words,
    ) -> Option<f32> {
        let mut loudest = None;
        while !self.is_full()
            && let Some(batch) = self.consumer.read(samples)
        {
            let start = batch.host_time.cast_signed() - began.cast_signed();
            // Before its first batch the ring knows no gap.
            let lost = if batch.gap.is_some() || self.open_gap {
                self.gap(start, words)
            } else {
                Duration::ZERO
            };
            self.part.frame += samples.len() as u64;
            self.part.end_ns = start + self.length(samples.len() as u64);
            let (source, end) = (self.part.source, self.part.end_ns);
            words.feed(source, lost, samples, end);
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
                self.gap(end, words);
            }
        }
        loudest
    }

    /// Records that nothing was accepted from the end of the last frame until `end`. Returns how long
    /// that was.
    fn gap(&mut self, end: i64, words: &mut Words) -> Duration {
        let (frame, start) = (self.part.frame, self.part.end_ns);
        let end = end.max(start);
        if mem::take(&mut self.open_gap) {
            self.push_gap(end, LossCause::InputBack);
            words.input_back(self.part.source, (frame, start), (frame, end));
        } else {
            self.push_gap(end, LossCause::Dropped);
            words.audio_lost(self.part.source, (frame, start), (frame, end));
        }
        Duration::from_nanos(end.abs_diff(start))
    }

    fn push_gap(&mut self, end: i64, cause: LossCause) {
        self.part.overflows.push(Overflow {
            start_frame: self.part.frame,
            end_frame: self.part.frame,
            start_ns: self.part.end_ns,
            end_ns: end,
            cause,
        });
        self.part.end_ns = end;
    }

    /// Whether the user has to be told now that the input is away. Then its words end here.
    fn tells_away(&mut self, now: i64, words: &mut Words) -> bool {
        let since = self.part.end_ns;
        if self.told || self.away.is_none() || self.is_full() || now - since < AWAY_AFTER_NS {
            return false;
        }
        self.told = true;
        if !mem::replace(&mut self.open_gap, true) {
            words.input_away(self.part.source, (self.part.frame, since));
        }
        true
    }

    /// The recording stops while the input is away. The ring does not know what is missing.
    fn end_away(&mut self, now: i64) {
        if self.lost.is_none() && mem::take(&mut self.open_gap) {
            self.push_gap(now.max(self.part.end_ns), LossCause::InputAway);
        }
    }

    /// The frame and time from which the lost input gave nothing: its end, or earlier if it gave
    /// only zeros before that.
    fn gap_from(&self, cutoff: Cutoff, began: u64) -> (u64, i64) {
        let end = self.part.end_ns;
        let Some(until) = self.allowed_until else {
            return (cutoff.frames, end);
        };
        let start = (until.cast_signed() - began.cast_signed()).clamp(0, end.max(0));
        let zeros = u128::from((end - start).unsigned_abs()) * u128::from(self.rate);
        let zeros = u64::try_from(zeros / 1_000_000_000).unwrap_or(u64::MAX);
        (cutoff.frames.saturating_sub(zeros), start)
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

fn end_input(generation: Generation, session: SessionId, cutoff: Cutoff, gap: (u64, i64)) -> Job {
    Job::EndInput {
        generation,
        session,
        cutoff,
        gap,
    }
}
