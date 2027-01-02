//! Answers from a project: when a question may be sent, what goes with it, and what to show.
//! `turnlilt-answer` sends it. The rules are in `docs/architecture/disclosure.md`.
//!
//! [`Answers`] has no clock and does no I/O. Nothing in it is stored.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use crate::UserText;
use crate::notes::{Project, ProjectId};
use crate::session::{Generation, Source};
use crate::transcript::{SegmentId, TranscriptView};

/// How far back the talk goes that is sent with a question.
pub const TALK_NS: i64 = 180_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SpeakingStyle {
    #[default]
    Natural,
    Professional,
    Casual,
}

/// A project that questions may be sent about. Its `Debug` output leaves the code folder out, because
/// a path has the name of the user.
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectToAsk {
    pub id: ProjectId,
    pub name: UserText,
    pub code: PathBuf,
    /// Its own, or else the one of the user.
    pub style: SpeakingStyle,
}

impl fmt::Debug for ProjectToAsk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProjectToAsk")
            .field("id", &self.id)
            .field("style", &self.style)
            .finish_non_exhaustive()
    }
}

impl ProjectToAsk {
    fn place(&self) -> (ProjectId, &Path) {
        (self.id, &self.code)
    }
}

/// What the user chose for answers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AnswerSettings {
    /// The user agreed that his questions go to Claude Code. Off until he turns it on.
    pub is_on: bool,
    /// The same as [`crate::Core::projects`].
    pub projects: Vec<Project>,
    /// The one that answers use and that new meetings belong to. One of `projects`.
    pub chosen: Option<ProjectId>,
    /// For every project without a style of its own.
    pub style: SpeakingStyle,
    /// What the user wants the wording to respect. Can be empty.
    pub instruction: UserText,
}

impl AnswerSettings {
    /// The project that questions may be sent about. None while answers are off, or if the chosen one
    /// has no code folder.
    pub fn project_to_ask(&self) -> Option<ProjectToAsk> {
        let project = self.project().filter(|_| self.is_on)?;
        Some(ProjectToAsk {
            id: project.id,
            code: project.code.clone()?,
            name: project.name.clone(),
            style: project.style.unwrap_or(self.style),
        })
    }

    pub fn project(&self) -> Option<&Project> {
        self.projects.iter().find(|it| Some(it.id) == self.chosen)
    }
}

/// A finished sentence or segment that somebody said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spoken {
    pub source: Source,
    pub text: UserText,
}

/// Each click on Find Answer gets a new one, so that a late result never lands under another question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AnswerId(pub u64);

/// Everything that is sent, except what the model reads in the copy of `folder`. Its `Debug` output
/// has only the number.
#[derive(Clone, PartialEq, Eq)]
pub struct Question {
    pub id: AnswerId,
    pub folder: PathBuf,
    pub sentence: UserText,
    /// Oldest first.
    pub talk: Vec<Spoken>,
    pub style: SpeakingStyle,
    pub instruction: UserText,
}

impl fmt::Debug for Question {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Question")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Certainty {
    /// Every quoted line is in its file, and nothing below applies.
    FoundInCode,
    /// Something is open, a quoted line is not there, or the answer says that something does not
    /// exist.
    NotCertain,
    NotFound,
}

/// A line of the project that proves the answer. Its `Debug` output has only the number of the line.
#[derive(Clone, PartialEq, Eq)]
pub struct Proof {
    /// Below the folder of the project.
    pub file: PathBuf,
    pub line: u32,
    pub quote: UserText,
}

impl fmt::Debug for Proof {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Proof")
            .field("line", &self.line)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    /// The question with the words that were meant.
    pub meant: UserText,
    pub certainty: Certainty,
    pub points: Vec<UserText>,
    pub proofs: Vec<Proof>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wording {
    pub style: SpeakingStyle,
    pub english: UserText,
    pub vietnamese: UserText,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AnswerProblem {
    /// There is no Claude Code on this Mac.
    NotInstalled,
    SignedOut,
    /// The folder is gone, or Git does not track it.
    ProjectUnreadable,
    TookTooLong,
    NotWorking,
}

/// Whether text has left the Mac. Nobody can know more than that it may have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Delivery {
    NotSent,
    MaySent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnswerEvent {
    /// Comes before the first byte of a request goes to Claude Code.
    Sending(AnswerId),
    Found(AnswerId, Arc<Facts>),
    Worded(AnswerId, Wording),
    Failed(AnswerId, AnswerProblem),
}

/// Receives events in order, from one thread. It must not wait.
pub type AnswerSink = Box<dyn Fn(AnswerEvent) + Send>;

/// Asks on its own thread. No method waits. One request runs at a time, and a new one ends the one
/// before it, which then gets no further event.
pub trait Answerer: Send + Sync {
    /// From now on `sink` gets every event.
    fn listen(&self, sink: AnswerSink);
    /// Gives [`AnswerEvent::Found`] and then [`AnswerEvent::Worded`], or one
    /// [`AnswerEvent::Failed`].
    fn ask(&self, question: Question);
    /// Ends the request that runs.
    fn stop(&self);
    /// Ends the request that runs and deletes the copy of the project.
    fn forget(&self);
}

/// What the panel shows of the answers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum AnswerView {
    #[default]
    Closed,
    Looking {
        sentence: UserText,
        project: UserText,
        since: Instant,
    },
    Ready {
        sentence: UserText,
        project: UserText,
        facts: Arc<Facts>,
        wording: Wording,
    },
    Stopped {
        sentence: UserText,
        delivery: Delivery,
    },
    Failed {
        sentence: UserText,
        problem: AnswerProblem,
        delivery: Delivery,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    question: Question,
    project: UserText,
    sent: bool,
    facts: Option<Arc<Facts>>,
}

impl Asked {
    const fn delivery(&self) -> Delivery {
        if self.sent {
            Delivery::MaySent
        } else {
            Delivery::NotSent
        }
    }
}

/// The one question that is open.
#[derive(Debug, Default)]
pub struct Answers {
    recording: Option<Generation>,
    project: Option<ProjectToAsk>,
    last: u64,
    asked: Option<Asked>,
    view: AnswerView,
}

impl Answers {
    /// Call it with every change of the meeting or of Settings, and with
    /// [`AnswerSettings::project_to_ask`]. Another recording or project drops the question, and so
    /// does none. Returns whether the requests and the copy of the project must go
    /// ([`Answerer::forget`]).
    #[must_use]
    pub fn follow(&mut self, recording: Option<Generation>, project: Option<ProjectToAsk>) -> bool {
        let before = self.project.as_ref().map(ProjectToAsk::place);
        let now = project.as_ref().map(ProjectToAsk::place);
        let is_same = self.recording == recording && before == now;
        self.project = project;
        if is_same {
            return false;
        }
        self.recording = recording;
        self.asked = None;
        self.view = AnswerView::Closed;
        true
    }

    /// Whether a question can be asked at all: a recording, and a project that may be sent.
    pub const fn is_possible(&self) -> bool {
        self.recording.is_some() && self.project.is_some()
    }

    /// The user clicked Find Answer on a sentence. Returns what to send.
    #[must_use]
    pub fn find(
        &mut self,
        sentence: UserText,
        talk: Vec<Spoken>,
        instruction: UserText,
        now: Instant,
    ) -> Option<Question> {
        self.recording?;
        let project = self.project.as_ref()?;
        self.last += 1;
        let question = Question {
            id: AnswerId(self.last),
            folder: project.code.clone(),
            sentence: sentence.clone(),
            talk,
            style: project.style,
            instruction,
        };
        self.asked = Some(Asked {
            question: question.clone(),
            project: project.name.clone(),
            sent: false,
            facts: None,
        });
        self.view = AnswerView::Looking {
            sentence,
            project: project.name.clone(),
            since: now,
        };
        Some(question)
    }

    /// The user does not want to wait. Returns whether a request runs ([`Answerer::stop`]).
    #[must_use]
    pub fn stop(&mut self) -> bool {
        if !matches!(self.view, AnswerView::Looking { .. }) {
            return false;
        }
        let Some(asked) = &self.asked else {
            return false;
        };
        self.view = AnswerView::Stopped {
            delivery: asked.delivery(),
            sentence: asked.question.sentence.clone(),
        };
        true
    }

    /// Takes the card away. Returns whether a request may run ([`Answerer::stop`]), also one that is not sent yet.
    #[must_use]
    pub fn close(&mut self) -> bool {
        self.asked = None;
        let runs = matches!(self.view, AnswerView::Looking { .. });
        self.view = AnswerView::Closed;
        runs
    }

    /// A result for any question but the open one is dropped. After a stop only
    /// [`AnswerEvent::Sending`] counts: it was on its way, so the text may have gone.
    pub fn hear(&mut self, event: AnswerEvent) {
        let id = match &event {
            AnswerEvent::Sending(id)
            | AnswerEvent::Found(id, _)
            | AnswerEvent::Worded(id, _)
            | AnswerEvent::Failed(id, _) => *id,
        };
        let asked = self.asked.as_mut();
        let Some(asked) = asked.filter(|it| it.question.id == id) else {
            return;
        };
        if let AnswerView::Stopped { delivery, .. } = &mut self.view {
            if matches!(event, AnswerEvent::Sending(_)) {
                *delivery = Delivery::MaySent;
            }
            return;
        }
        match event {
            AnswerEvent::Sending(_) => asked.sent = true,
            AnswerEvent::Found(_, facts) => asked.facts = Some(facts),
            AnswerEvent::Worded(_, wording) => {
                let Some(facts) = asked.facts.clone() else {
                    return;
                };
                self.view = AnswerView::Ready {
                    sentence: asked.question.sentence.clone(),
                    project: asked.project.clone(),
                    facts,
                    wording,
                };
            }
            AnswerEvent::Failed(_, problem) => {
                self.view = AnswerView::Failed {
                    sentence: asked.question.sentence.clone(),
                    problem,
                    delivery: asked.delivery(),
                };
            }
        }
    }

    pub const fn view(&self) -> &AnswerView {
        &self.view
    }
}

/// The finished words of both sides before the sentence in `segment`, at most [`TALK_NS`] back,
/// oldest first. Words that somebody began before it and ended after it began are left out whole,
/// because nobody knows which of them came later. Of that segment itself only what comes before the sentence. Nothing if it is unknown.
pub fn talk_before(
    transcript: &TranscriptView,
    segment: SegmentId,
    sentence: &UserText,
) -> Vec<Spoken> {
    let Some(asked) = transcript.segments.iter().find(|it| it.id == segment) else {
        return Vec::new();
    };
    let begins = asked.start_ns;
    let mut before: Vec<_> = transcript
        .segments
        .iter()
        .filter(|it| it.is_final && it.id != segment)
        .filter(|it| it.end_ns <= begins && it.end_ns >= begins.saturating_sub(TALK_NS))
        .collect();
    before.sort_by_key(|it| it.start_ns);
    let spoken = |it: &crate::transcript::Segment| Spoken {
        source: it.source,
        text: it.text.clone(),
    };
    let lead_in = asked.text.as_str().split_once(sentence.as_str());
    let lead_in = lead_in.map(|(before, _)| before.trim());
    let lead_in = lead_in.filter(|it| !it.is_empty()).map(|it| Spoken {
        source: asked.source,
        text: it.into(),
    });
    before.into_iter().map(spoken).chain(lead_in).collect()
}

#[cfg(test)]
mod tests;
