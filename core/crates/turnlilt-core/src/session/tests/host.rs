//! A fake Mac, store, timer and pump. They answer only when a test says so, in any order that the
//! real ones could. Nothing here reads the coordinator.

use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use crate::audio::{EndCause, InputProblem};
use crate::session::*;

pub type InputKey = (Generation, Source);

/// The gate that the audio path would keep per input.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Gate {
    pub open: bool,
    pub accepted: u64,
}

/// A call from the coordinator, in order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GateCall {
    Open(InputKey),
    Close(InputKey),
}

#[derive(Clone, Default)]
pub struct FakeGates {
    pub gates: BTreeMap<InputKey, Gate>,
    pub calls: Vec<GateCall>,
}

impl Gates for FakeGates {
    fn open(&mut self, generation: Generation, source: Source) {
        self.calls.push(GateCall::Open((generation, source)));
        self.gates.entry((generation, source)).or_default().open = true;
    }

    fn close(&mut self, generation: Generation, source: Source) -> u64 {
        self.calls.push(GateCall::Close((generation, source)));
        let gate = self.gates.entry((generation, source)).or_default();
        gate.open = false;
        gate.accepted
    }
}

/// What the system really did with an input, whether or not the coordinator knows it yet.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Device {
    Opening(OperationId),
    Open,
    Closing(OperationId),
    Off,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RowState {
    Preparing,
    Recording,
    Finished(SaveResult),
}

/// One stored session.
#[derive(Clone, Debug)]
pub struct Row {
    pub generation: Generation,
    pub saved: SavedSetup,
    pub state: RowState,
    /// What the store answered to the final save.
    pub length: Duration,
    pub committed: BTreeMap<Source, u64>,
    pub write_failed: bool,
    /// Sources with a gap, as the final save reports them.
    pub missing: Vec<MissingAudio>,
    commits_ended: bool,
    /// Whether all words were there when speech ended or the final save was asked for.
    words: Option<Words>,
}

/// How much of the speech became text by the end.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Words {
    All,
    Part,
    None,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Timer {
    Setup,
    Open(Source),
    Close(Source),
    Drain,
    Speech,
    Switch,
}

#[derive(Clone, Default)]
pub struct Host {
    pub gates: FakeGates,
    pub devices: BTreeMap<InputKey, Device>,
    /// Each input reports on its own serial queue.
    pub device_replies: BTreeMap<Source, VecDeque<Event>>,
    pub input_checks: VecDeque<OperationId>,
    pub destination_checks: VecDeque<OperationId>,
    pub timers: Vec<(OperationId, Timer)>,
    pub rows: Vec<Row>,
    /// The store works through these one at a time.
    jobs: VecDeque<Effect>,
    commit: Option<(Generation, Vec<(Source, u64)>)>,
    pub store_replies: VecDeque<Event>,
    /// Sessions whose last words are still to come.
    pub speech: VecDeque<Generation>,
    /// Commits that landed after `EndCommits` as the only data of their session.
    pub only_late_commit: bool,
    /// A commit failed after the coordinator had given up on commits.
    pub late_commit_failed: bool,
    /// A commit began that left out accepted frames of another input.
    pub commit_skipped_input: bool,
    /// A session was removed although it had recorded.
    pub removed_recording: bool,
    ids: u8,
}

fn id(number: u8) -> [u8; 16] {
    [number; 16]
}

impl Host {
    /// Takes over the work that one event produced.
    pub fn accept(&mut self, effects: &[Effect]) {
        for effect in effects {
            match effect {
                Effect::CheckInputs { operation, .. } => self.input_checks.push_back(*operation),
                Effect::CheckDestination { operation, .. } => {
                    self.destination_checks.push_back(*operation);
                }
                Effect::OpenInput {
                    operation,
                    generation,
                    source,
                } => {
                    let device = Device::Opening(*operation);
                    self.devices.insert((*generation, *source), device);
                }
                Effect::CloseInput {
                    operation,
                    generation,
                    source,
                } => {
                    let device = Device::Closing(*operation);
                    self.devices.insert((*generation, *source), device);
                }
                Effect::SetDeadline { operation, .. } => {
                    self.timers.push((*operation, timer(*operation, effects)));
                }
                Effect::Prepare { .. }
                | Effect::Discard { .. }
                | Effect::RecordingStarted { .. } => {
                    if let Effect::RecordingStarted {
                        generation,
                        missing,
                        ..
                    } = effect
                    {
                        for source in missing {
                            self.lacks(*generation, *source, true);
                        }
                    }
                    self.jobs.push_back(effect.clone());
                }
                Effect::Finalize { generation, .. } => {
                    self.hear_words(*generation, Words::Part);
                    self.jobs.push_back(effect.clone());
                }
                Effect::EndCommits { generation } => {
                    if let Some(row) = self.row(*generation) {
                        row.commits_ended = true;
                    }
                }
                Effect::Drain { generation, .. } => self.speech.push_back(*generation),
                Effect::EndWords { generation } => self.hear_words(*generation, Words::Part),
                Effect::InputLost {
                    generation, cutoff, ..
                } => self.lacks(*generation, cutoff.source, cutoff.frames == 0),
                Effect::Panel(_) | Effect::Publish(_) | Effect::ReadyToQuit => {}
            }
        }
    }

    fn lacks(&mut self, generation: Generation, source: Source, whole: bool) {
        let length = Duration::from_secs(1);
        let missing = MissingAudio {
            source,
            length,
            most_at_once: length,
            whole,
        };
        if let Some(row) = self.row(generation) {
            row.missing.push(missing);
        }
    }

    /// Only the first answer counts.
    pub fn hear_words(&mut self, generation: Generation, words: Words) {
        if let Some(row) = self.row(generation) {
            row.words.get_or_insert(words);
        }
    }

    fn row(&mut self, generation: Generation) -> Option<&mut Row> {
        self.rows
            .iter_mut()
            .find(|row| row.generation == generation)
    }

    /// The oldest input of this source in a state that `wanted` accepts.
    pub fn device(&self, source: Source, wanted: fn(Device) -> bool) -> Option<InputKey> {
        self.devices
            .iter()
            .find(|((_, s), device)| *s == source && wanted(**device))
            .map(|(key, _)| *key)
    }

    fn device_reply(&mut self, source: Source, event: Event) {
        self.device_replies
            .entry(source)
            .or_default()
            .push_back(event);
    }

    /// The system answers an open request. The answer still has to reach the coordinator.
    pub fn open_ends(&mut self, source: Source, opened: bool) -> bool {
        let Some(key) = self.device(source, |device| matches!(device, Device::Opening(_))) else {
            return false;
        };
        let after = if opened { Device::Open } else { Device::Off };
        let Some(Device::Opening(operation)) = self.devices.insert(key, after) else {
            return false;
        };
        let result = if opened {
            Ok(())
        } else {
            Err(InputProblem::Failed)
        };
        self.device_reply(source, Event::OpenAnswered { operation, result });
        true
    }

    pub fn close_ends(&mut self, source: Source) -> bool {
        let Some(key) = self.device(source, |device| matches!(device, Device::Closing(_))) else {
            return false;
        };
        let Some(Device::Closing(operation)) = self.devices.insert(key, Device::Off) else {
            return false;
        };
        let overloads = 1;
        self.device_reply(
            source,
            Event::Closed {
                operation,
                overloads,
            },
        );
        true
    }

    /// The input stops by itself, for example because it was unplugged. It still needs a close.
    pub fn input_ends(&mut self, source: Source) -> bool {
        let Some((generation, _)) = self.device(source, |device| device == Device::Open) else {
            return false;
        };
        let cause = EndCause::DeviceGone;
        self.device_reply(
            source,
            Event::InputEnded {
                generation,
                source,
                cause,
            },
        );
        true
    }

    /// One frame arrives from an input that the system has open, wanted or not. Returns the input
    /// if its gate accepted the frame.
    pub fn frame(&mut self, source: Source) -> Option<InputKey> {
        let running = |device| matches!(device, Device::Open | Device::Closing(_));
        let key = self.device(source, running)?;
        let gate = self.gates.gates.get_mut(&key).filter(|gate| gate.open)?;
        gate.accepted += 1;
        Some(key)
    }

    /// Starts one transaction for what these inputs have accepted.
    pub fn commit_begins(&mut self, inputs: Inputs) -> bool {
        if self.commit.is_some() || !self.jobs.is_empty() {
            return false;
        }
        let gates = &self.gates.gates;
        let accepted = |generation, source| {
            let gate = gates.get(&(generation, source));
            gate.map_or(0, |gate| gate.accepted)
        };
        for row in self.rows.iter().rev() {
            if row.state != RowState::Recording || row.write_failed || row.commits_ended {
                continue;
            }
            let offsets: Vec<_> = Source::ALL
                .into_iter()
                .filter(|source| inputs.contains(*source))
                .map(|source| (source, accepted(row.generation, source)))
                .filter(|(source, frames)| {
                    *frames > row.committed.get(source).copied().unwrap_or(0)
                })
                .collect();
            if !offsets.is_empty() {
                self.commit_skipped_input = Source::ALL.into_iter().any(|source| {
                    let committed = row.committed.get(&source).copied().unwrap_or(0);
                    !inputs.contains(source) && accepted(row.generation, source) > committed
                });
                self.commit = Some((row.generation, offsets));
                return true;
            }
        }
        false
    }

    pub fn commit_ends(&mut self, landed: bool) -> bool {
        let Some((generation, offsets)) = self.commit.take() else {
            return false;
        };
        let Some(row) = self.rows.iter_mut().find(|r| r.generation == generation) else {
            return true;
        };
        if !landed {
            self.late_commit_failed |= row.commits_ended;
            row.write_failed = true;
            self.store_replies
                .push_back(Event::WriteFailed { generation });
            return true;
        }
        self.only_late_commit |= row.commits_ended && row.committed.is_empty();
        for (source, through) in offsets {
            row.committed.insert(source, through);
            self.store_replies.push_back(Event::Committed {
                generation,
                source,
                through,
            });
        }
        true
    }

    pub fn commit_runs(&self) -> bool {
        self.commit.is_some()
    }

    pub fn has_job(&self) -> bool {
        self.commit.is_none() && !self.jobs.is_empty()
    }

    /// The store performs its next job, once a running commit has ended.
    pub fn store_runs(&mut self, works: bool) -> bool {
        if !self.has_job() {
            return false;
        }
        match self.jobs.pop_front() {
            Some(Effect::Prepare {
                operation,
                generation,
                note,
                ..
            }) => {
                let result = self.prepare(generation, note, works);
                self.store_replies
                    .push_back(Event::Prepared { operation, result });
            }
            Some(Effect::Discard { session }) => {
                let recorded =
                    |row: &Row| row.saved.session == session && row.state != RowState::Preparing;
                self.removed_recording |= self.rows.iter().any(recorded);
                self.rows.retain(|row| row.saved.session != session);
            }
            Some(Effect::RecordingStarted { generation, .. }) => {
                if let Some(row) = self.row(generation) {
                    row.state = RowState::Recording;
                    row.write_failed = !works;
                }
                if !works {
                    self.store_replies
                        .push_back(Event::WriteFailed { generation });
                }
            }
            Some(Effect::Finalize {
                operation,
                generation,
                complete,
                cutoffs,
                ..
            }) => {
                let Some(row) = self.row(generation) else {
                    return true;
                };
                let committed = |source| row.committed.get(&source).copied().unwrap_or(0);
                let all = cutoffs.iter().all(|c| committed(c.source) == c.frames);
                let result = if complete && all && works && !row.write_failed {
                    match row.words {
                        Some(Words::All) => SaveResult::Complete,
                        Some(Words::None) => SaveResult::NothingTranscribed,
                        _ => SaveResult::WordsMissing,
                    }
                } else if row.committed.values().any(|frames| *frames > 0) {
                    SaveResult::Partial
                } else {
                    SaveResult::Nothing
                };
                row.state = RowState::Finished(result);
                let length =
                    Duration::from_secs(row.committed.values().copied().max().unwrap_or(0));
                row.length = length;
                let missing = row.missing.clone();
                self.store_replies.push_back(Event::Finalized {
                    operation,
                    result,
                    length,
                    audio: KeptAudio::NotKept,
                    missing,
                });
            }
            _ => {}
        }
        true
    }

    fn prepare(
        &mut self,
        generation: Generation,
        note: NoteChoice,
        works: bool,
    ) -> Result<SavedSetup, Blocker> {
        if !works {
            return Err(Blocker::SetupNotSaved);
        }
        self.ids += 1;
        let note = match note {
            NoteChoice::New => NoteId(id(self.ids)),
            NoteChoice::Existing(note) => {
                if !self.rows.iter().any(|row| row.saved.note == note) {
                    return Err(Blocker::PlaceMissing);
                }
                note
            }
        };
        let saved = SavedSetup {
            session: SessionId(id(self.ids)),
            note,
        };
        self.rows.push(Row {
            generation,
            saved,
            state: RowState::Preparing,
            length: Duration::ZERO,
            committed: BTreeMap::new(),
            write_failed: false,
            missing: Vec::new(),
            commits_ended: false,
            words: None,
        });
        Ok(saved)
    }
}

/// The request that a deadline belongs to.
fn timer(operation: OperationId, effects: &[Effect]) -> Timer {
    let kind = effects.iter().find_map(|effect| match effect {
        Effect::CheckInputs { operation: id, .. } if *id == operation => Some(Timer::Setup),
        Effect::CheckDestination { operation: id, .. } if *id == operation => Some(Timer::Switch),
        Effect::OpenInput {
            operation: id,
            source,
            ..
        } if *id == operation => Some(Timer::Open(*source)),
        Effect::CloseInput {
            operation: id,
            source,
            ..
        } if *id == operation => Some(Timer::Close(*source)),
        _ => None,
    });
    let drains = effects
        .iter()
        .any(|effect| matches!(effect, Effect::Drain { .. }));
    let mut own = effects.iter().filter_map(|effect| match effect {
        Effect::SetDeadline { operation, .. } => Some(*operation),
        _ => None,
    });
    // The end of a capture sets the drain deadline and then the one for speech.
    let last = own.next_back() == Some(operation);
    kind.unwrap_or(if drains && last {
        Timer::Speech
    } else {
        Timer::Drain
    })
}
