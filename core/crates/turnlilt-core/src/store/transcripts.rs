//! Stored words. Only finals and gaps, as one unbroken beginning per source. They do not depend on
//! kept audio, so expiry never touches them.

use rusqlite::types::{Assign, FromSql, FromSqlError, FromSqlResult, ToSql, ValueRef};
use rusqlite::{Row, Transaction, params};

use super::sessions::{Fault, SessionId, Source, frames, one};
use super::{Store, step};
use crate::transcript::{
    Gap, GapReason, Language, Segment, SegmentId, TranscriptPart, TranscriptView,
};
use crate::{CoreError, UserText};

impl GapReason {
    const STORED: [(Self, &str); 7] = [
        (Self::AudioLost, "overflow"),
        (Self::InputLost, "device"),
        (Self::NotOpened, "not_opened"),
        (Self::QueueFull, "queue_full"),
        (Self::EngineFailed, "engine_failed"),
        (Self::NoEngine, "no_engine"),
        (Self::Incomplete, "interrupted"),
    ];
}

impl ToSql for GapReason {
    fn to_sql(&self, target: Assign<'_>) -> rusqlite::Result<()> {
        let stored = Self::STORED.iter().find(|(reason, _)| reason == self);
        stored.map(|(_, text)| *text).to_sql(target)
    }
}

impl FromSql for GapReason {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let value = value.as_str()?;
        let stored = Self::STORED.iter().find(|(_, text)| *text == value);
        stored
            .map(|(reason, _)| *reason)
            .ok_or(FromSqlError::InvalidType)
    }
}

impl Store {
    /// Adds finished text of a running session, for all given sources together. Text never goes
    /// past the committed offset of its source, and nothing stored is ever replaced. Repeating the
    /// last successful commit changes nothing. Any other content for stored audio is refused.
    pub(crate) fn commit_transcript(
        &mut self,
        session: &SessionId,
        parts: &[TranscriptPart],
    ) -> Result<(), CoreError> {
        self.change(|tx, _| {
            for part in parts {
                commit_part(tx, session, part)?;
            }
            Ok(())
        })
    }
}

fn commit_part(
    tx: &Transaction<'_>,
    session: &SessionId,
    part: &TranscriptPart,
) -> Result<(), Fault> {
    let through = frames(part.through)?;
    let input = Source::from(part.source);
    let stored: i64 = tx
        .prepare_cached(
            "SELECT transcribed FROM session_inputs
             WHERE session_id = ?1 AND source = ?2 AND transcribed <= ?3
                 AND (SELECT state FROM sessions WHERE id = ?1) IN ('recording', 'stopping')",
        )?
        .query_row(params![session.0, input, through], |row| row.get(0))?;
    if through == stored {
        if part.segments.is_empty() && part.gaps.is_empty() {
            return Ok(());
        }
        // Only the last commit again, word for word.
        let known = read(tx, session)?;
        let same = part.segments.iter().all(|new| known.segments.contains(new))
            && part.gaps.iter().all(|new| known.gaps.contains(new));
        return if same { Ok(()) } else { Err(Fault::Refused) };
    }
    // Frame and time ranges of a segment or gap that belongs in this part.
    let range = |source, start: (u64, i64), end: (u64, i64)| {
        let (first, last) = (frames(start.0)?, frames(end.0)?);
        let fits = source == part.source && first >= stored && first < last && last <= through;
        if fits && start.1 <= end.1 {
            Ok((first, last))
        } else {
            Err(Fault::Refused)
        }
    };
    for segment in &part.segments {
        let (start, end) = range(
            segment.source,
            (segment.start_frame, segment.start_ns),
            (segment.end_frame, segment.end_ns),
        )?;
        if !segment.is_final {
            return Err(Fault::Refused);
        }
        one(tx
            .prepare_cached(
                "INSERT INTO segments (session_id, id, source, revision, start_frame, end_frame,
                     start_ns, end_ns, text, language)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT (session_id, id) DO NOTHING",
            )?
            .execute(params![
                session.0,
                frames(segment.id.0)?,
                input,
                segment.revision,
                start,
                end,
                segment.start_ns,
                segment.end_ns,
                segment.text.as_str(),
                segment.language.as_ref().map(Language::as_str),
            ])?)?;
    }
    for gap in &part.gaps {
        let end = gap.end.ok_or(Fault::Refused)?;
        let (first, last) = range(gap.source, (gap.start_frame, gap.start_ns), end)?;
        if !gap.reason.is_speech() {
            return Err(Fault::Refused);
        }
        tx.execute(
            "INSERT INTO transcript_gaps
                 (session_id, source, start_frame, end_frame, start_ns, end_ns, reason)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                session.0,
                input,
                first,
                last,
                gap.start_ns,
                end.1,
                gap.reason
            ],
        )?;
    }
    step(tx)?;
    // A table rule refuses text that is ahead of its committed audio.
    tx.execute(
        "UPDATE session_inputs SET transcribed = ?3 WHERE session_id = ?1 AND source = ?2",
        params![session.0, input, through],
    )?;
    Ok(())
}

/// The words of a session in meeting order.
pub(super) fn segments(
    conn: &rusqlite::Connection,
    session: &SessionId,
) -> Result<Vec<Segment>, Fault> {
    Ok(conn
        .prepare_cached(
            "SELECT id, source, revision, start_frame, end_frame, start_ns, end_ns, text, language
             FROM segments WHERE session_id = ?1 ORDER BY start_ns, id",
        )?
        .query_map([&session.0], |row| {
            Ok(Segment {
                id: SegmentId(count(row, 0)?),
                source: row.get::<_, Source>(1)?.into(),
                revision: row.get(2)?,
                start_frame: count(row, 3)?,
                end_frame: count(row, 4)?,
                start_ns: row.get(5)?,
                end_ns: row.get(6)?,
                text: UserText::from(row.get_ref(7)?.as_str()?),
                language: row.get_ref(8)?.as_str_or_null()?.and_then(Language::new),
                is_final: true,
                at_pause: false,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

/// The words of a session in meeting order, with every gap. Needs no audio.
pub(super) fn read(
    conn: &rusqlite::Connection,
    session: &SessionId,
) -> Result<TranscriptView, Fault> {
    conn.query_row("SELECT 1 FROM sessions WHERE id = ?1", [&session.0], |_| {
        Ok(())
    })?;
    let segments = segments(conn, session)?;
    // Where the audio ends early, the words end at the same place or before it.
    let gaps = conn
        .prepare_cached(
            "SELECT source, start_frame, start_ns, end_frame, end_ns, reason FROM (
                 SELECT * FROM transcript_gaps WHERE session_id = ?1
                 UNION ALL
                 SELECT session_id, source, start_frame, end_frame, start_ns, end_ns, reason
                 FROM gaps WHERE session_id = ?1 AND NOT (
                     reason = 'interrupted' AND source IN (
                         SELECT source FROM transcript_gaps
                         WHERE session_id = ?1 AND reason = 'interrupted'))
             ) ORDER BY start_ns, source, start_frame",
        )?
        .query_map([&session.0], |row| {
            let end: Option<i64> = row.get(3)?;
            let end_ns: Option<i64> = row.get(4)?;
            Ok(Gap {
                source: row.get::<_, Source>(0)?.into(),
                start_frame: count(row, 1)?,
                start_ns: row.get(2)?,
                // Without a time the gap lasts until the end, whatever frames are known.
                end: match (end, end_ns) {
                    (Some(_), Some(ns)) => Some((count(row, 3)?, ns)),
                    _ => None,
                },
                reason: row.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(TranscriptView {
        revision: u64::MAX,
        segments,
        gaps,
    })
}

fn count(row: &Row<'_>, column: usize) -> rusqlite::Result<u64> {
    let value: i64 = row.get(column)?;
    u64::try_from(value).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(column, value))
}
