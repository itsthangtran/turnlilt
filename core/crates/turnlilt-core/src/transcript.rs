//! What was said in one session, while it is spoken and after it is stored.
//!
//! [`Transcript`] holds the live state. It has no clock and does no I/O. Each session has its own,
//! so a result of an earlier session never reaches it. Only finals and gaps are stored. A partial
//! lives in memory and is lost with the process.
//!
//! Frames are offsets within one source, at the rate of its device. Times are nanoseconds from the
//! start of the recording.

use crate::UserText;
pub use crate::session::Source;

/// A language tag such as `vi` or `en-IN`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Language(String);

impl Language {
    /// `None` for anything that does not look like a tag, so that no words can end up here.
    pub fn new(tag: &str) -> Option<Self> {
        let mut parts = tag.split('-');
        let language = parts.next()?;
        let valid = matches!(language.len(), 2..=3)
            && language.bytes().all(|byte| byte.is_ascii_lowercase())
            && parts.all(|part| {
                matches!(part.len(), 2..=8) && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
            });
        valid.then(|| Self(tag.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Unique and stable within its session, from 1. Never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SegmentId(pub u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub id: SegmentId,
    pub source: Source,
    /// Which result for this segment it is.
    pub revision: u32,
    pub start_frame: u64,
    pub end_frame: u64,
    pub start_ns: i64,
    pub end_ns: i64,
    pub text: UserText,
    pub language: Option<Language>,
    /// Never changes again.
    pub is_final: bool,
    /// The speaker had just paused when this text was read. Until the next text of the segment. With
    /// a final: the segment ended because the speaker was quiet, and not in the middle of speech. Not
    /// stored, so an earlier meeting never says it.
    pub at_pause: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GapReason {
    /// Audio was dropped before anything could use it.
    AudioLost,
    /// The input ended by itself.
    InputLost,
    /// The input never opened.
    NotOpened,
    /// Recognition fell behind and left this audio out. Kept audio still has it.
    QueueFull,
    EngineFailed,
    /// There was no usable speech model.
    NoEngine,
    /// The end is missing, after a deadline or because Turnlilt ended first.
    Incomplete,
}

impl GapReason {
    /// Only words are missing, not audio.
    pub(crate) const fn is_speech(self) -> bool {
        matches!(self, Self::QueueFull | Self::EngineFailed | Self::NoEngine)
    }
}

/// A stretch of one source without words, although someone may have spoken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gap {
    pub source: Source,
    pub start_frame: u64,
    pub start_ns: i64,
    /// End frame and time. `None` while it goes on. A lost input that never returns keeps it that way.
    pub end: Option<(u64, i64)>,
    pub reason: GapReason,
}

/// Everything to show, by meeting time. A live and a stored transcript look the same.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TranscriptView {
    /// Grows with every change. Clients drop a view that is older than the one shown. A stored
    /// transcript has the highest value, because it no longer changes.
    pub revision: u64,
    pub segments: Vec<Segment>,
    pub gaps: Vec<Gap>,
}

/// A result for a segment. It replaces the whole earlier result.
#[derive(Debug, Clone)]
pub struct Update {
    pub segment: SegmentId,
    /// From 1, and higher with every result.
    pub revision: u32,
    /// Never after the audio that the source gave. A final goes to the store only once the audio up to
    /// here is committed, and the store refuses any other.
    pub end_frame: u64,
    pub end_ns: i64,
    pub text: UserText,
    pub language: Option<Language>,
    /// Closes the segment. Without words it then disappears.
    pub is_final: bool,
    /// As in [`Segment::at_pause`].
    pub at_pause: bool,
}

/// What became of an [`Update`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    Changed,
    /// Not newer than the result it has. Dropped.
    Stale,
    /// The segment already had its final. Dropped and counted in [`Transcript::faults`].
    AfterFinal,
    /// No such segment. Dropped.
    Unknown,
}

/// What one source has ready for the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptPart {
    pub(crate) source: Source,
    /// Everything before this frame is in `segments`, in `gaps`, quiet or already stored.
    pub(crate) through: u64,
    pub(crate) segments: Vec<Segment>,
    pub(crate) gaps: Vec<Gap>,
}

impl TranscriptPart {
    pub(crate) fn has_words(&self) -> bool {
        !self.segments.is_empty()
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct Reach {
    /// Everything before this frame has been judged.
    heard: u64,
    /// Everything before this frame was given to the store.
    taken: u64,
}

#[derive(Debug, Default)]
pub struct Transcript {
    revision: u64,
    last_id: u64,
    open: Vec<Segment>,
    finals: Vec<Segment>,
    gaps: Vec<Gap>,
    reach: [Reach; 2],
    faults: u32,
}

impl Transcript {
    /// Begins a segment where the voice detector found speech. Several may be open while their
    /// finals are still to come.
    pub fn open(&mut self, source: Source, start_frame: u64, start_ns: i64) -> SegmentId {
        self.last_id += 1;
        let id = SegmentId(self.last_id);
        // What the store already has does not change, also when speech turns out to begin earlier.
        let start_frame = start_frame.max(self.reach[source as usize].taken);
        self.open.push(Segment {
            id,
            source,
            revision: 0,
            start_frame,
            end_frame: start_frame,
            start_ns,
            end_ns: start_ns,
            text: UserText::default(),
            language: None,
            is_final: false,
            at_pause: false,
        });
        id
    }

    pub fn apply(&mut self, update: Update) -> Applied {
        let id = update.segment;
        let Some(index) = self.open.iter().position(|segment| segment.id == id) else {
            if id.0 == 0 || id.0 > self.last_id {
                return Applied::Unknown;
            }
            self.faults = self.faults.saturating_add(1);
            return Applied::AfterFinal;
        };
        let segment = &mut self.open[index];
        if update.revision <= segment.revision {
            return Applied::Stale;
        }
        segment.revision = update.revision;
        segment.end_frame = update.end_frame.max(segment.start_frame + 1);
        segment.end_ns = update.end_ns.max(segment.start_ns);
        segment.text = update.text;
        segment.language = update.language;
        segment.at_pause = update.at_pause;
        self.revision += 1;
        if update.is_final {
            let mut segment = self.open.remove(index);
            segment.is_final = true;
            if has_words(&segment) {
                self.finals.push(segment);
            }
        }
        Applied::Changed
    }

    /// Every frame of `source` before `through` is quiet, in a segment or in a gap.
    pub fn heard(&mut self, source: Source, through: u64) {
        let heard = &mut self.reach[source as usize].heard;
        *heard = through.max(*heard);
    }

    /// Shows a gap. One about speech is also stored with the segments. The store learns the others
    /// from the capture.
    pub fn gap(&mut self, mut gap: Gap) {
        gap.start_frame = gap.start_frame.max(self.reach[gap.source as usize].taken);
        if gap.end.is_some_and(|(end, _)| end <= gap.start_frame) && gap.reason.is_speech() {
            return;
        }
        let at = self
            .gaps
            .partition_point(|other| other.start_ns <= gap.start_ns);
        self.gaps.insert(at, gap);
        self.revision += 1;
    }

    /// Forgets the gap of an input that is gone, before the one that replaces it.
    pub(crate) fn drop_open_loss(&mut self, source: Source) {
        self.gaps.retain(|gap| {
            gap.source != source || gap.reason != GapReason::InputLost || gap.end.is_some()
        });
    }

    /// Where audio of the source was lost next after this frame.
    pub(crate) fn next_loss(&self, source: Source, after: u64) -> Option<u64> {
        let is_loss = |gap: &Gap| matches!(gap.reason, GapReason::AudioLost | GapReason::InputLost);
        let of_source = |gap: &&Gap| gap.source == source && is_loss(gap);
        let frames = self
            .gaps
            .iter()
            .filter(of_source)
            .map(|gap| gap.start_frame);
        frames.filter(|frame| *frame > after).min()
    }

    /// Takes what can be stored now, given the committed offset of each source. Text waits for an
    /// earlier segment of its source and for the commit of its audio, so the store always holds a
    /// complete beginning. Each result is given out once: a store that fails has to end the
    /// session.
    pub fn take_unsaved(&mut self, committed: &[(Source, u64)]) -> Vec<TranscriptPart> {
        let mut parts = Vec::new();
        for &(source, committed) in committed {
            let Reach { heard, taken } = self.reach[source as usize];
            let of_source = |segment: &&Segment| segment.source == source;
            let open = self.open.iter().filter(of_source);
            let limit = open.map(|segment| segment.start_frame).min();
            let mut through = heard.min(committed).min(limit.unwrap_or(u64::MAX));
            let finals: Vec<_> = self
                .finals
                .iter()
                .filter(of_source)
                .filter(|segment| segment.end_frame > taken)
                .collect();
            let gaps: Vec<_> = self
                .gaps
                .iter()
                .filter(|gap| gap.source == source && gap.reason.is_speech())
                .filter_map(|gap| Some((gap, gap.end?.0)))
                .filter(|(_, end)| *end > taken)
                .collect();
            // Never cut through a segment or a gap. Moving back may reach into another one.
            loop {
                let crossed = finals
                    .iter()
                    .map(|segment| (segment.start_frame, segment.end_frame))
                    .chain(gaps.iter().map(|(gap, end)| (gap.start_frame, *end)))
                    .filter(|(start, end)| *start < through && *end > through)
                    .map(|(start, _)| start)
                    .min();
                match crossed {
                    Some(start) => through = start,
                    None => break,
                }
            }
            if through <= taken {
                continue;
            }
            self.reach[source as usize].taken = through;
            parts.push(TranscriptPart {
                source,
                through,
                segments: finals
                    .into_iter()
                    .filter(|segment| segment.end_frame <= through)
                    .cloned()
                    .collect(),
                gaps: gaps
                    .into_iter()
                    .filter(|(_, end)| *end <= through)
                    .map(|(gap, _)| *gap)
                    .collect(),
            });
        }
        parts
    }

    /// Finals and partials with words, and every gap.
    pub fn view(&self) -> TranscriptView {
        let spoken = self.open.iter().filter(|segment| has_words(segment));
        let mut segments: Vec<_> = self.finals.iter().chain(spoken).cloned().collect();
        segments.sort_by_key(order);
        TranscriptView {
            revision: self.revision,
            segments,
            gaps: self.gaps.clone(),
        }
    }

    /// Results that came after a final. The engine broke its contract.
    pub fn faults(&self) -> u32 {
        self.faults
    }
}

fn has_words(segment: &Segment) -> bool {
    !segment.text.as_str().trim().is_empty()
}

/// Meeting time first. The rest only keeps equal times in a stable order.
fn order(segment: &Segment) -> (i64, SegmentId) {
    (segment.start_ns, segment.id)
}

/// Turns frames of one source into meeting time. Feed it the same marks and gaps as the store, so
/// that text and audio stay together also when the clock of the device drifts.
#[derive(Debug)]
pub struct SourceClock {
    rate: u32,
    /// Frame and time, both ascending.
    marks: Vec<(u64, i64)>,
    /// The newest mark may still be replaced.
    loose: bool,
}

impl SourceClock {
    /// Marks closer together than this are merged, so an hour needs few of them.
    const SPACING_NS: i64 = 1_000_000_000;

    /// `rate` is in frames per second and not zero.
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            marks: Vec::new(),
            loose: false,
        }
    }

    /// The end of a batch.
    pub fn mark(&mut self, frame: u64, ns: i64) {
        if self.loose
            && let [.., (_, before), last] = &mut self.marks[..]
            && ns - *before < Self::SPACING_NS
        {
            *last = (frame, ns);
            return;
        }
        self.marks.push((frame, ns));
        self.loose = true;
    }

    /// Frames that never arrived. Time may have moved on by more or less than their number.
    pub fn gap(&mut self, start: (u64, i64), end: (u64, i64)) {
        self.marks.extend([start, end]);
        self.loose = false;
    }

    /// When the frame begins.
    pub fn start_ns(&self, frame: u64) -> i64 {
        // At a gap without frames, the later time.
        let after = self.marks.partition_point(|(mark, _)| *mark <= frame);
        match after.checked_sub(1).map(|index| self.marks[index]) {
            Some(mark) if mark.0 == frame => mark.1,
            _ => self.count_from(after, frame),
        }
    }

    /// When the frame before this offset ends.
    pub fn end_ns(&self, frame: u64) -> i64 {
        // At a gap without frames, the earlier time.
        self.count_from(self.marks.partition_point(|(mark, _)| *mark < frame), frame)
    }

    /// Counts back from the next mark, because nothing was lost before it. Counts on from the last
    /// mark when there is no next one.
    fn count_from(&self, next: usize, frame: u64) -> i64 {
        let mark = self.marks.get(next).or(self.marks.last());
        let (mark, ns) = mark.copied().unwrap_or_default();
        let frames = i128::from(frame) - i128::from(mark);
        let ns = i128::from(ns) + frames * 1_000_000_000 / i128::from(self.rate);
        i64::try_from(ns.max(0)).unwrap_or(i64::MAX)
    }
}

#[cfg(test)]
mod tests;
