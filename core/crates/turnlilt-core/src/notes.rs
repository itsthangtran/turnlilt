//! Stored notes, for lists, for reopening and for finding words again. Times of day are
//! milliseconds since 1970.

use std::collections::HashMap;
use std::fmt;
use std::mem;
use std::ops::Range;
use std::path::PathBuf;

use crate::UserText;
use crate::answers::SpeakingStyle;
use crate::captions::{joining, split};
pub use crate::session::{KeptAudio, MissingAudio, NoteId, SessionId, Source};
use crate::transcript::{Segment, SegmentId, TranscriptView};

/// A project has this many characters in its name at most.
pub const PROJECT_NAME: usize = 60;
/// A note has this many characters in its title at most.
pub const NOTE_TITLE: usize = 200;

/// Which project. Stays the same when it is renamed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProjectId(pub [u8; 16]);

/// What meetings belong to, and what answers are found in. Having one allows nothing to be sent. Its
/// `Debug` output leaves the code folder out, because a path has the name of the user.
#[derive(Clone, PartialEq, Eq)]
pub struct Project {
    pub id: ProjectId,
    pub name: UserText,
    /// The folder that answers read. No other project has it. Without one nothing can be asked.
    pub code: Option<PathBuf>,
    /// `None` is the style of the user, [`crate::answers::AnswerSettings::style`].
    pub style: Option<SpeakingStyle>,
}

impl fmt::Debug for Project {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Project")
            .field("id", &self.id)
            .field("style", &self.style)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteSummary {
    pub id: NoteId,
    pub title: UserText,
    pub created_at: i64,
    /// `None` is No Project.
    pub project: Option<ProjectId>,
    /// In the order they were recorded.
    pub sessions: Vec<SessionSummary>,
}

impl NoteSummary {
    /// It records or saves, so it cannot be deleted now.
    pub fn is_in_use(&self) -> bool {
        self.sessions.iter().any(|it| it.state.is_in_use())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSummary {
    pub id: SessionId,
    pub state: SessionState,
    pub started_at: i64,
    /// `None` until the recording stops.
    pub ended_at: Option<i64>,
    /// Everything before this time is saved, in nanoseconds from the start of the recording. Words
    /// can end earlier if audio was kept or if only words are missing. A part that speech left out
    /// never changes it, in the middle or up to the end: the gaps of the transcript show it.
    pub saved_ns: i64,
    pub audio: KeptAudio,
    /// At most one for each source, the microphone first. A missing end is not here, because
    /// `saved_ns` shows it.
    pub missing: Vec<MissingAudio>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionState {
    Preparing,
    Recording,
    /// Stopped, and still saving.
    Stopping,
    Saved,
    /// Something is missing. Everything up to [`SessionSummary::saved_ns`] is there.
    Recoverable,
    /// All audio was committed, but some words are missing: the end, or a second or more of one
    /// source.
    WordsMissing,
    /// Speech could not be transcribed, and the audio was not kept. So nothing of the content is
    /// there, although nothing failed to save.
    NothingTranscribed,
    /// The audio is incomplete, and there is nothing to show: no committed audio, or no word of a
    /// transcript whose audio was not kept.
    Failed,
}

impl SessionState {
    pub const fn is_in_use(self) -> bool {
        matches!(self, Self::Preparing | Self::Recording | Self::Stopping)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub summary: NoteSummary,
    /// One for each session of the summary, in the same order.
    pub transcripts: Vec<TranscriptView>,
    /// The same words cut into sentences, for each session. Together they hold every word of the
    /// transcript once. Vietnamese that comes after Stop appears when the note is read again, see
    /// [`crate::State::translations_revision`].
    pub sentences: Vec<Vec<Sentence>>,
}

/// A stretch of the stored words of one segment. These words never change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub segment: SegmentId,
    /// Bytes of [`crate::transcript::Segment::text`].
    pub range: Range<usize>,
}

/// One sentence of a stored session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sentence {
    pub source: Source,
    /// When its segment began, in nanoseconds from the start of the recording.
    pub start_ns: i64,
    /// Where its words are: one place, or one for each part if pauses cut it. Never empty. The first
    /// one identifies the sentence in its session.
    pub places: Vec<Place>,
    /// Its parts read as one sentence, so this can differ from the segments in a sign or a capital
    /// letter.
    pub english: UserText,
    /// `None` when it was not translated, or not yet. For these words. If the segment ended inside of
    /// a sentence that was already whole on the screen, it is for all of that one and says more.
    pub vietnamese: Option<UserText>,
}

/// A note in which a search found something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub note: NoteId,
    pub title: UserText,
    pub created_at: i64,
    pub project: Option<ProjectId>,
    /// Bytes of the title to mark, in order. Empty when the title does not have all the words.
    pub title_matches: Vec<Range<usize>>,
    /// In the order of the meeting.
    pub lines: Vec<FoundLine>,
    /// The note has more lines than were asked for.
    pub has_more: bool,
}

/// A sentence that has all the words, in English and Vietnamese together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundLine {
    pub session: SessionId,
    /// Equal to the one in [`Note::sentences`], unless Vietnamese came in between.
    pub sentence: Sentence,
    /// Bytes to mark in [`Sentence::english`], in order.
    pub english: Vec<Range<usize>>,
    /// Bytes to mark in [`Sentence::vietnamese`], in order.
    pub vietnamese: Vec<Range<usize>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Translated {
    pub(crate) first: (SegmentId, usize),
    pub(crate) end: (SegmentId, usize),
    pub(crate) vietnamese: UserText,
}

pub(crate) struct Cuts<'a> {
    segments: &'a [Segment],
    translated: Vec<(Range<usize>, &'a Translated)>,
    taken: Vec<Vec<(Range<usize>, Option<usize>)>>,
}

impl<'a> Cuts<'a> {
    pub(crate) fn new(segments: &'a [Segment], translations: &'a [Translated]) -> Self {
        let places: HashMap<_, _> = (segments.iter().enumerate())
            .map(|(index, segment)| (segment.id, index))
            .collect();
        let translated = translations.iter().filter_map(|it| {
            let (first, last) = (*places.get(&it.first.0)?, *places.get(&it.end.0)?);
            Some((first..last + 1, it))
        });
        let mut cuts = Self {
            segments,
            translated: translated.collect(),
            taken: vec![Vec::new(); segments.len()],
        };
        let mut taken = mem::take(&mut cuts.taken);
        for (number, (parts, _)) in cuts.translated.iter().enumerate() {
            for (part, range) in cuts.parts(number) {
                let begins = (part == parts.start).then_some(number);
                taken[part].push((range, begins));
            }
        }
        for taken in &mut taken {
            taken.sort_unstable_by_key(|(range, _)| range.start);
        }
        cuts.taken = taken;
        cuts
    }

    pub(crate) fn translated(&self) -> impl Iterator<Item = (Range<usize>, &'a UserText)> {
        let translated = self.translated.iter();
        translated.map(|(parts, it)| (parts.clone(), &it.vietnamese))
    }

    fn parts(&self, number: usize) -> impl Iterator<Item = (usize, Range<usize>)> {
        let (parts, translated) = &self.translated[number];
        let source = self.segments[parts.start].source;
        let of_source = parts
            .clone()
            .filter(move |it| self.segments[*it].source == source);
        of_source.map(move |part| {
            let is_first = part == parts.start;
            let is_last = part + 1 == parts.end;
            let start = if is_first { translated.first.1 } else { 0 };
            let whole = self.segments[part].text.as_str().len();
            (part, start..if is_last { translated.end.1 } else { whole })
        })
    }

    pub(crate) fn sentences(&self, index: usize) -> Vec<Sentence> {
        let text = self.segments[index].text.as_str();
        let mut sentences = Vec::new();
        let mut from = 0;
        let end = (text.len()..text.len(), None);
        for (taken, begins) in self.taken[index].iter().chain([&end]) {
            for piece in split(&text[from..taken.start]) {
                let start = from + text[from..].find(piece).unwrap_or_default();
                from = start + piece.len();
                sentences.push(self.sentence([(index, start..from)].into_iter(), None));
            }
            if let Some(number) = *begins {
                let vietnamese = self.translated[number].1.vietnamese.clone();
                sentences.push(self.sentence(self.parts(number), Some(vietnamese)));
            }
            from = taken.end;
        }
        sentences
    }

    fn sentence(
        &self,
        parts: impl Iterator<Item = (usize, Range<usize>)>,
        vietnamese: Option<UserText>,
    ) -> Sentence {
        let mut english = String::new();
        let mut first = None;
        let places = parts.map(|(index, range)| {
            let segment = &self.segments[index];
            first.get_or_insert(segment);
            let part = &segment.text.as_str()[range.clone()];
            english = match english.as_str() {
                "" => part.to_owned(),
                before => joining::english(before, part),
            };
            Place {
                segment: segment.id,
                range,
            }
        });
        let places = places.collect();
        let first = first.expect("a sentence has a part");
        Sentence {
            source: first.source,
            start_ns: first.start_ns,
            places,
            english: english.into(),
            vietnamese,
        }
    }
}

pub(crate) fn sentences(segments: &[Segment], translations: &[Translated]) -> Vec<Sentence> {
    let cuts = Cuts::new(segments, translations);
    (0..segments.len())
        .flat_map(|it| cuts.sentences(it))
        .collect()
}
