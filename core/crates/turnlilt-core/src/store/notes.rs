//! Reads notes for lists and for reopening.

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ValueRef};
use rusqlite::{Connection, params};

use super::Store;
use super::sessions::{self, Fault, SAVED_NS, Source, missing_audio};
use super::{library, transcripts};
use crate::notes::{self, KeptAudio, Note, NoteId, NoteSummary, SessionState, SessionSummary};
use crate::transcript::TranscriptView;
use crate::{CoreError, ErrorCode, UserText};

impl FromSql for SessionState {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        Ok(match value.as_str()? {
            "preparing" => Self::Preparing,
            "recording" => Self::Recording,
            "stopping" => Self::Stopping,
            "saved" => Self::Saved,
            "recoverable" => Self::Recoverable,
            "words_missing" => Self::WordsMissing,
            "nothing_transcribed" => Self::NothingTranscribed,
            "failed" => Self::Failed,
            _ => return Err(FromSqlError::InvalidType),
        })
    }
}

/// One value for all sources of the row of `sessions`: a state, or the only source that is gone.
pub(super) const AUDIO: &str = "(SELECT CASE
        WHEN sum(media.state = 'retained') = count(*) THEN 'retained'
        WHEN sum(media.state = 'retained') > 0
            THEN max(iif(media.state = 'retained', NULL, media.source))
        WHEN sum(media.state = 'unavailable') > 0 THEN 'unavailable'
        WHEN count(*) > 0 THEN 'deleted'
    END FROM media WHERE session_id = sessions.id AND frames > 0)";

impl FromSql for KeptAudio {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        Ok(match value.as_str_or_null()? {
            None => Self::NotKept,
            Some("retained") => Self::Kept,
            Some("unavailable") => Self::Unavailable,
            Some("deleted") => Self::Deleted,
            Some(_) => Self::Partly {
                missing: Source::column_result(value)?.into(),
            },
        })
    }
}

impl Store {
    /// Newest first.
    pub(crate) fn notes(&self) -> Result<Vec<NoteSummary>, CoreError> {
        summaries(&self.conn, None).map_err(read_error)
    }

    pub(crate) fn note(&self, id: &NoteId) -> Result<Note, CoreError> {
        let read = || {
            let summary = summaries(&self.conn, Some(*id))?.pop();
            let summary = summary.ok_or(Fault::Refused)?;
            let transcripts = summary
                .sessions
                .iter()
                .map(|session| transcripts::read(&self.conn, &session.id.into()))
                .collect::<Result<Vec<_>, _>>()?;
            let sentences = (summary.sessions.iter().zip(&transcripts))
                .map(|(session, transcript): (_, &TranscriptView)| {
                    let translations = library::translations(&self.conn, &session.id.into())?;
                    Ok(notes::sentences(&transcript.segments, &translations))
                })
                .collect::<Result<_, Fault>>()?;
            Ok(Note {
                summary,
                transcripts,
                sentences,
            })
        };
        read().map_err(read_error)
    }
}

fn summaries(conn: &Connection, only: Option<NoteId>) -> Result<Vec<NoteSummary>, Fault> {
    let mut query = conn.prepare_cached(&format!(
        "SELECT notes.id, title, created_at, sessions.id, state, started_at, ended_at, {SAVED_NS},
             {AUDIO}, folder_id
         FROM notes JOIN sessions ON note_id = notes.id
         WHERE ?1 IS NULL OR notes.id = ?1
         ORDER BY created_at DESC, notes.rowid DESC, ordinal"
    ))?;
    let mut rows = query.query(params![only.map(|id| sessions::NoteId::from(id).0)])?;
    let mut notes: Vec<NoteSummary> = Vec::new();
    while let Some(row) = rows.next()? {
        let damaged = |_| Fault::Damaged;
        let id = NoteId::try_from(&sessions::NoteId(row.get(0)?)).map_err(damaged)?;
        let session = sessions::SessionId(row.get(3)?);
        let session = SessionSummary {
            missing: missing_audio(conn, &session)?,
            id: (&session).try_into().map_err(damaged)?,
            state: row.get(4)?,
            started_at: row.get(5)?,
            ended_at: row.get(6)?,
            saved_ns: row.get(7)?,
            audio: row.get(8)?,
        };
        match notes.last_mut() {
            Some(note) if note.id == id => note.sessions.push(session),
            _ => notes.push(NoteSummary {
                id,
                title: UserText::from(row.get::<_, String>(1)?),
                created_at: row.get(2)?,
                folder: row.get(9)?,
                sessions: vec![session],
            }),
        }
    }
    Ok(notes)
}

/// A failed read is not a failed write.
pub(super) fn read_error(fault: Fault) -> CoreError {
    CoreError::new(match fault {
        Fault::Refused => ErrorCode::RequestInvalid,
        Fault::Write | Fault::Damaged => ErrorCode::StoreUnavailable,
        Fault::Is(code) => code,
    })
}
