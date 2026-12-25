//! Reads notes for lists and for reopening.

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ValueRef};
use rusqlite::{Connection, params};

use super::Store;
use super::sessions::{self, Fault, SAVED_NS};
use super::transcripts;
use crate::notes::{Note, NoteId, NoteSummary, SessionState, SessionSummary};
use crate::{CoreError, ErrorCode, UserText};

impl FromSql for SessionState {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        Ok(match value.as_str()? {
            "preparing" => Self::Preparing,
            "recording" => Self::Recording,
            "stopping" => Self::Stopping,
            "saved" => Self::Saved,
            "recoverable" => Self::Recoverable,
            "failed" => Self::Failed,
            _ => return Err(FromSqlError::InvalidType),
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
                .collect::<Result<_, _>>()?;
            Ok(Note {
                summary,
                transcripts,
            })
        };
        read().map_err(read_error)
    }
}

fn summaries(conn: &Connection, only: Option<NoteId>) -> Result<Vec<NoteSummary>, Fault> {
    let mut query = conn.prepare_cached(&format!(
        "SELECT notes.id, title, created_at, sessions.id, state, started_at, ended_at, {SAVED_NS}
         FROM notes JOIN sessions ON note_id = notes.id
         WHERE ?1 IS NULL OR notes.id = ?1
         ORDER BY created_at DESC, notes.rowid DESC, ordinal"
    ))?;
    let mut rows = query.query(params![only.map(|id| sessions::NoteId::from(id).0)])?;
    let mut notes: Vec<NoteSummary> = Vec::new();
    while let Some(row) = rows.next()? {
        let damaged = |_| Fault::Damaged;
        let id = NoteId::try_from(&sessions::NoteId(row.get(0)?)).map_err(damaged)?;
        let session = SessionSummary {
            id: (&sessions::SessionId(row.get(3)?))
                .try_into()
                .map_err(damaged)?,
            state: row.get(4)?,
            started_at: row.get(5)?,
            ended_at: row.get(6)?,
            saved_ns: row.get(7)?,
        };
        match notes.last_mut() {
            Some(note) if note.id == id => note.sessions.push(session),
            _ => notes.push(NoteSummary {
                id,
                title: UserText::from(row.get::<_, String>(1)?),
                created_at: row.get(2)?,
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
    })
}
