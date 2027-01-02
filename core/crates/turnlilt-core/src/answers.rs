//! Answers from a project: when a question may be sent, what goes with it, and what to show.
//! `turnlilt-answer` sends it. The rules are in `docs/architecture/disclosure.md`.
//!
//! [`Answers`] has no clock and does no I/O. Nothing in it is stored.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use crate::UserText;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProjectId(pub i64);

/// A folder that the user added in Settings. Adding it allows nothing to be sent. Its `Debug` output
/// leaves the folder out, because a path has the name of the user.
#[derive(Clone, PartialEq, Eq)]
pub struct Project {
    pub id: ProjectId,
    pub name: UserText,
    pub folder: PathBuf,
    pub style: SpeakingStyle,
}

impl fmt::Debug for Project {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Project")
            .field("id", &self.id)
            .field("style", &self.style)
            .finish_non_exhaustive()
    }
}

/// What the user chose in Settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AnswerSettings {
    /// In the order in which they were added.
    pub projects: Vec<Project>,
    /// The one that answers use. One of `projects`, if there is any.
    pub chosen: Option<ProjectId>,
    /// The style that a new project begins with.
    pub new_style: SpeakingStyle,
    /// What the user wants the wording to respect. Can be empty.
    pub instruction: UserText,
}

impl AnswerSettings {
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

/// Each click that asks for something gets a new one, also one on another style, so that a late
/// result never lands under another question or style.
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

/// Says facts that are already there in another style. Reads no project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rewording {
    pub id: AnswerId,
    pub facts: Arc<Facts>,
    pub style: SpeakingStyle,
    pub instruction: UserText,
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
    fn reword(&self, rewording: Rewording);
    /// Ends the request that runs.
    fn stop(&self);
    /// Ends the request that runs and deletes the copy of the project.
    fn forget(&self);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Ask(Question),
    Reword(Rewording),
}

/// What the panel shows of the answers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum AnswerView {
    #[default]
    Closed,
    /// Nothing was sent. Show exactly this talk if the user wants to see it.
    Consent {
        sentence: UserText,
        project: UserText,
        talk: Vec<Spoken>,
        /// What the user wants for the wording. It goes too, unless it is empty.
        instruction: UserText,
    },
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
        /// Another style is on its way.
        next: Option<SpeakingStyle>,
        /// The last try of another style failed. The wording from before stays.
        style_failed: bool,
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
    waits_for: AnswerId,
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

/// The one question that is open, and the consent of this recording.
#[derive(Debug, Default)]
pub struct Answers {
    recording: Option<Generation>,
    project: Option<Project>,
    agreed: bool,
    last: u64,
    asked: Option<Asked>,
    view: AnswerView,
}

impl Answers {
    /// Call it with every change of the meeting or of Settings. Another recording, or another
    /// project, takes the consent back and drops the question. Returns whether the requests and
    /// the copy of the project must go ([`Answerer::forget`]).
    #[must_use]
    pub fn follow(&mut self, recording: Option<Generation>, project: Option<&Project>) -> bool {
        let place = |it: &Project| (it.id, it.folder.clone());
        let is_same =
            self.recording == recording && self.project.as_ref().map(place) == project.map(place);
        self.project = project.cloned();
        if is_same {
            return false;
        }
        self.recording = recording;
        self.agreed = false;
        self.asked = None;
        self.view = AnswerView::Closed;
        true
    }

    /// Whether a question can be asked at all: a recording and a project.
    pub const fn is_possible(&self) -> bool {
        self.recording.is_some() && self.project.is_some()
    }

    /// The user clicked Find Answer on a sentence. Without consent it is only shown what would be
    /// sent, and [`Self::agree`] gives the request.
    pub fn find(
        &mut self,
        sentence: UserText,
        talk: Vec<Spoken>,
        instruction: UserText,
        now: Instant,
    ) -> Option<Request> {
        self.recording?;
        let project = self.project.as_ref()?;
        self.last += 1;
        let question = Question {
            id: AnswerId(self.last),
            folder: project.folder.clone(),
            sentence: sentence.clone(),
            talk: talk.clone(),
            style: project.style,
            instruction: instruction.clone(),
        };
        let project = project.name.clone();
        self.asked = Some(Asked {
            waits_for: question.id,
            question,
            project: project.clone(),
            sent: false,
            facts: None,
        });
        if self.agreed {
            return self.send(now);
        }
        self.view = AnswerView::Consent {
            sentence,
            project,
            talk,
            instruction,
        };
        None
    }

    /// The user read what would be sent and agreed, for the rest of this recording.
    pub fn agree(&mut self, now: Instant) -> Option<Request> {
        if !matches!(self.view, AnswerView::Consent { .. }) {
            return None;
        }
        self.agreed = true;
        self.send(now)
    }

    fn send(&mut self, now: Instant) -> Option<Request> {
        let asked = self.asked.as_ref()?;
        self.view = AnswerView::Looking {
            sentence: asked.question.sentence.clone(),
            project: asked.project.clone(),
            since: now,
        };
        Some(Request::Ask(asked.question.clone()))
    }

    /// The user chose another style for the answer that shows.
    pub fn reword(&mut self, style: SpeakingStyle) -> Option<Request> {
        let asked = self.asked.as_mut().filter(|_| self.agreed)?;
        let AnswerView::Ready {
            facts,
            wording,
            next,
            style_failed,
            ..
        } = &mut self.view
        else {
            return None;
        };
        if next.unwrap_or(wording.style) == style {
            return None;
        }
        *style_failed = false;
        *next = Some(style);
        self.last += 1;
        asked.waits_for = AnswerId(self.last);
        Some(Request::Reword(Rewording {
            id: asked.waits_for,
            facts: Arc::clone(facts),
            style,
            instruction: asked.question.instruction.clone(),
        }))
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

    /// Takes the card away: Not Now, or its close button. A consent that was given stays. Returns
    /// whether a request may run ([`Answerer::stop`]), also one that is not sent yet.
    #[must_use]
    pub fn close(&mut self) -> bool {
        self.asked = None;
        let runs = matches!(
            self.view,
            AnswerView::Looking { .. } | AnswerView::Ready { next: Some(_), .. }
        );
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
        let asked = self.asked.as_mut().filter(|_| self.agreed);
        let Some(asked) = asked.filter(|it| it.waits_for == id) else {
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
                    next: None,
                    style_failed: false,
                };
            }
            AnswerEvent::Failed(_, problem) => match &mut self.view {
                AnswerView::Ready {
                    next, style_failed, ..
                } => {
                    *next = None;
                    *style_failed = true;
                }
                _ => {
                    self.view = AnswerView::Failed {
                        sentence: asked.question.sentence.clone(),
                        problem,
                        delivery: asked.delivery(),
                    };
                }
            },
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
