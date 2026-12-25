//! Reads notes for lists and for reopening.

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ValueRef};
use rusqlite::{Connection, params};

use super::Store;
use super::sessions::{Fault, NoteId, SAVED_NS, SessionId};
use super::transcripts;
use crate::notes::{Note, NoteSummary, SessionState, SessionSummary};
use crate::transcript::Text;
use crate::{CoreError, ErrorCode};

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
            let summary = summaries(&self.conn, Some(id))?.pop();
            let summary = summary.ok_or(Fault::Refused)?;
            let transcripts = summary
                .sessions
                .iter()
                .map(|session| transcripts::read(&self.conn, &session.id))
                .collect::<Result<_, _>>()?;
            Ok(Note {
                summary,
                transcripts,
            })
        };
        read().map_err(read_error)
    }
}

fn summaries(conn: &Connection, only: Option<&NoteId>) -> Result<Vec<NoteSummary>, Fault> {
    let mut query = conn.prepare_cached(&format!(
        "SELECT notes.id, title, created_at, sessions.id, state, started_at, ended_at, {SAVED_NS}
         FROM notes JOIN sessions ON note_id = notes.id
         WHERE ?1 IS NULL OR notes.id = ?1
         ORDER BY created_at DESC, notes.rowid DESC, ordinal"
    ))?;
    let mut rows = query.query(params![only.map(|id| &id.0)])?;
    let mut notes: Vec<NoteSummary> = Vec::new();
    while let Some(row) = rows.next()? {
        let id = row.get_ref(0)?.as_str().map_err(rusqlite::Error::from)?;
        let session = SessionSummary {
            id: SessionId(row.get(3)?),
            state: row.get(4)?,
            started_at: row.get(5)?,
            ended_at: row.get(6)?,
            saved_ns: row.get(7)?,
        };
        match notes.last_mut() {
            Some(note) if note.id.0 == id => note.sessions.push(session),
            _ => notes.push(NoteSummary {
                id: NoteId(id.to_owned()),
                title: Text::from(row.get_ref(1)?.as_str().map_err(rusqlite::Error::from)?),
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
        Fault::Write => ErrorCode::StoreUnavailable,
    })
}
