//! Transcripts for the tests of the note window. Invented words only.

use turnlilt_core::transcript::{Gap, GapReason, Segment, SegmentId, Source, TranscriptView};

pub const MIC: Source = Source::Microphone;
pub const OTHERS: Source = Source::SystemAudio;
/// Monday, 14 December 2026, 10:00 UTC.
pub const START: i64 = 1_797_242_400_000;

const SECOND: i64 = 1_000_000_000;

pub fn said(id: u64, source: Source, at: i64, words: &str) -> Segment {
    Segment {
        id: SegmentId(id),
        source,
        revision: 1,
        start_frame: at.unsigned_abs() * 48_000,
        end_frame: (at.unsigned_abs() + 3) * 48_000,
        start_ns: at * SECOND,
        end_ns: (at + 3) * SECOND,
        text: words.into(),
        language: None,
        is_final: true,
        at_pause: false,
    }
}

pub fn saying(id: u64, source: Source, at: i64, words: &str) -> Segment {
    Segment {
        is_final: false,
        ..said(id, source, at, words)
    }
}

pub fn gap(source: Source, at: i64, end: Option<i64>, reason: GapReason) -> Gap {
    Gap {
        source,
        start_frame: at.unsigned_abs() * 48_000,
        start_ns: at * SECOND,
        end: end.map(|end| (end.unsigned_abs() * 48_000, end * SECOND)),
        reason,
    }
}

pub fn view(revision: u64, mut segments: Vec<Segment>, mut gaps: Vec<Gap>) -> TranscriptView {
    segments.sort_by_key(|it| (it.start_ns, it.id));
    gaps.sort_by_key(|it| it.start_ns);
    TranscriptView {
        revision,
        segments,
        gaps,
    }
}

/// A short talk with every kind of row.
pub fn talk() -> Vec<Segment> {
    vec![
        said(
            1,
            OTHERS,
            4,
            "Good morning. Shall we start with the budget?",
        ),
        said(
            2,
            MIC,
            9,
            "Yes. Nguyễn Thị Phương Thảo sent the numbers yesterday.",
        ),
        said(
            3,
            MIC,
            14,
            "Chị Thảo nói rằng ngân sách quý tới sẽ được duyệt trước thứ Sáu.",
        ),
        said(
            4,
            OTHERS,
            31,
            "The travel line is still too high for the second quarter, so I would like to move \
             part of it into the offsite, which most of the group already plans to attend, and \
             then look at the total again before we send it to finance.",
        ),
    ]
}
