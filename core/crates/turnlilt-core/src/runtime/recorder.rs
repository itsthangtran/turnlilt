use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};
use std::mem;
use std::sync::Arc;
#[cfg(test)]
use std::sync::mpsc::SyncSender;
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

const TICK: Duration = Duration::from_millis(50);
const WORDS_INTERVAL: Duration = Duration::from_millis(250);
const COMMIT_INTERVAL: Duration = Duration::from_secs(1);
pub(super) const MAX_SECONDS_WAITING_FOR_STORE: usize = 2;
const AWAY_AFTER_NS: i64 = 1_000_000_000;
const EXPIRY_INTERVAL: Duration = Duration::from_secs(60 * 60);
pub(super) const ENGINE_REST: Duration = Duration::from_secs(60);

pub(crate) enum Work {
    Effect(Effect),
    Input(Owner, InputEvent),
    Speech(Generation, SpeechEvent),
    Prepared(u64, bool),
    Offered(bool),
    Done(Done),
    Idle,
    Woke,
    DeadlinesUntil(u64),
    Translations(Vec<WholeTranslation>),
    StoreBroke,
    End,
    #[cfg(test)]
    Settled {
        reply: Sender<bool>,
        after_store: bool,
    },
    #[cfg(test)]
    Hold(SyncSender<()>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Owner {
    Session(Generation, Source),
    Destination(OperationId, Source),
}

struct Check {
    operation: OperationId,
    waiting: Vec<Source>,
    input: Option<Box<dyn CaptureInput>>,
}

struct Input {
    device: Box<dyn CaptureInput>,
    open: Option<OperationId>,
    close: Option<OperationId>,
    ring_until_recording: Option<(Consumer, u32)>,
    away: Option<EndCause>,
}

struct Recording {
    generation: Generation,
    session: SessionId,
    began: u64,
    keeps_audio: bool,
    tracks: Vec<Track>,
    words: Words,
    last_commit: u64,
    awaits_commit_answer: bool,
    draining: bool,
    unsent_end: Option<End>,
}

struct Track {
    consumer: Consumer,
    rate: u32,
    part: Part,
    committed: u64,
    ended: bool,
    lost: Option<Cutoff>,
    allowed_until: Option<u64>,
    away: Option<EndCause>,
    told: bool,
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
    offered: bool,
    prepared: bool,
    rest_at: Option<u64>,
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
            next_expiry: now,
            samples: Vec::new(),
        }
    }

    pub(crate) fn run(&mut self, work: &Receiver<Work>) -> bool {
        #[cfg(test)]
        let mut quiet_since_answer = true;
        loop {
            let waited_for = match work.recv_timeout(self.pause()) {
                Err(RecvTimeoutError::Disconnected) => return true,
                received => received.ok(),
            };
            let heard_at = self.shared.platform.now();
            let mut next = waited_for.or_else(|| work.try_recv().ok());
            #[cfg(test)]
            let mut asked = None;
            #[cfg(test)]
            let mut hold = None;
            while let Some(received) = next {
                #[cfg(test)]
                {
                    quiet_since_answer &= matches!(received, Work::Settled { .. });
                }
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
                        if offered && self.shared.state().speech == SpeechState::NotWorking {
                            self.prepared = false;
                        }
                        self.prepare_or_release();
                    }
                    Work::Woke => self.next_expiry = heard_at,
                    Work::DeadlinesUntil(now) => self.pass_deadlines(now),
                    Work::Translations(whole) => self.send(Job::Translations(whole)),
                    #[cfg(test)]
                    Work::Settled { reply, after_store } => asked = Some((reply, after_store)),
                    #[cfg(test)]
                    Work::Hold(stands) => hold = Some(stands),
                }
                self.queue_due_deadlines_behind_answers();
                next = work.try_recv().ok();
            }
            self.pass_time(heard_at);
            self.read(heard_at);
            self.show_words();
            #[cfg(test)]
            if let Some((reply, after_store)) = asked {
                let quiet = mem::replace(&mut quiet_since_answer, true);
                if after_store {
                    self.send(Job::Settled(reply, quiet));
                } else {
                    let _ = reply.send(quiet);
                }
            }
            #[cfg(test)]
            if let Some(stands) = hold {
                let _ = stands.send(()).and_then(|()| stands.send(()));
            }
        }
    }

    pub(crate) fn give_up(self) -> Vec<(Generation, Source)> {
        let opened = |(key, input): (_, Input)| input.open.map(|_| key);
        self.inputs.into_iter().filter_map(opened).collect()
    }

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

    fn queue_due_deadlines_behind_answers(&self) {
        if let Some(Reverse((at, _))) = self.timers.peek() {
            let now = self.shared.platform.now();
            if *at <= now {
                let _ = self.shared.work.send(Work::DeadlinesUntil(now));
            }
        }
    }

    fn pass_deadlines(&mut self, now: u64) {
        while let Some(Reverse((at, operation))) = self.timers.peek().copied()
            && at <= now
        {
            self.timers.pop();
            self.shared.apply(Event::Deadline { operation });
        }
    }

    fn pass_time(&mut self, now: u64) {
        self.pass_deadlines(now);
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
                    recording.unsent_end = Some(End {
                        cutoffs,
                        at: ended_at,
                        reason,
                    });
                }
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
            Effect::EndCommits { .. }
            | Effect::Panel(_)
            | Effect::Publish(_)
            | Effect::ReadyToQuit => {}
        }
    }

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

    fn create(&self, owner: Owner) -> Box<dyn CaptureInput> {
        let (Owner::Session(_, source) | Owner::Destination(_, source)) = owner;
        let work = self.shared.work.clone();
        let report = move |event| {
            let _ = work.send(Work::Input(owner, event));
        };
        self.shared.platform.input(source, Box::new(report))
    }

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
            ring_until_recording: None,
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
                    input.ring_until_recording = Some((consumer, rate));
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

    fn done(&mut self, done: Done) {
        match done {
            Done::Prepared { operation, result } => {
                self.keeps_audio = result.is_ok_and(|(_, keep_audio)| keep_audio != KeepAudio::Off);
                let result = result.map(|(saved, _)| saved);
                self.shared.apply(Event::Prepared { operation, result });
            }
            Done::Committed { generation, parts } => {
                if let Some(recording) = self.recording_of(generation) {
                    recording.awaits_commit_answer = false;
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
            self.shared
                .change(|state| state.transcript = Some(Arc::new(view)));
        }
    }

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
                let (consumer, rate) = input.ring_until_recording.take()?;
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
            awaits_commit_answer: false,
            draining: false,
            unsent_end: None,
        });
    }

    fn read(&mut self, heard_at: u64) {
        let Some(recording) = &mut self.recording else {
            return;
        };
        let now = self.shared.platform.now();
        let at = now.cast_signed() - recording.began.cast_signed();
        let heard = heard_at.cast_signed() - recording.began.cast_signed();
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
        if recording.tracks.iter().all(|track| track.lost.is_none())
            && let Some(end) = recording.unsent_end.take()
        {
            let _ = self.jobs.send(Job::Stop { session, end });
        }
        let keeps_audio = recording.keeps_audio;
        let due = recording.draining
            || now.saturating_sub(recording.last_commit) >= nanos(COMMIT_INTERVAL)
            || recording.tracks.iter().any(Track::is_full);
        if recording.awaits_commit_answer || !due {
            return;
        }
        let new = |track: &&mut Track| track.part.frame > track.committed;
        let parts: Vec<_> = recording
            .tracks
            .iter_mut()
            .filter(new)
            .map(|track| track.take(keeps_audio))
            .collect();
        let stored = |track: &Track| (track.part.source, track.part.frame);
        let stored: Vec<_> = recording.tracks.iter().map(stored).collect();
        let words = recording.words.unsaved(&stored);
        if !parts.is_empty() || !words.is_empty() {
            recording.awaits_commit_answer = true;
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
            #[cfg(test)]
            Work::Settled { reply, .. } => {
                let _ = reply.send(true);
            }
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
        let microphone_popped_first = Source::ALL.into_iter().rev();
        Self {
            operation,
            waiting: microphone_popped_first
                .filter(|source| inputs.contains(*source))
                .collect(),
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
        self.part.samples.len() >= self.rate as usize * MAX_SECONDS_WAITING_FOR_STORE
    }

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
            let lost = if batch.gap.is_some() || self.open_gap {
                self.gap(start, words)
            } else {
                Duration::ZERO
            };
            self.part.frame += samples.len() as u64;
            self.part.end_ns = start + self.length(samples.len() as u64);
            let (source, end) = (self.part.source, self.part.end_ns);
            words.feed(source, lost, samples, (start, end));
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

    fn end_away(&mut self, now: i64) {
        if self.lost.is_none() && mem::take(&mut self.open_gap) {
            self.push_gap(now.max(self.part.end_ns), LossCause::InputAway);
        }
    }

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

    fn length(&self, frames: u64) -> i64 {
        let ns = u128::from(frames) * 1_000_000_000 / u128::from(self.rate);
        i64::try_from(ns).unwrap_or(i64::MAX)
    }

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
