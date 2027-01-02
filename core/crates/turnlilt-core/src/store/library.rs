use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::notes::read_error;
use super::sessions::{self, Fault, SessionId, frames, one};
use super::{Store, backups, fault_point, transcripts};
use crate::captions::{self, Part, WholeTranslation};
use crate::notes::{Found, NOTE_TITLE, NoteId, Translated};
use crate::search::Spoken;
use crate::transcript::SegmentId;
use crate::{CoreError, ErrorCode, UserText};

enum Kept {
    Stored,
    WaitsForItsWords,
    Dropped,
}

pub(crate) type Waiting = (SessionId, WholeTranslation);

impl Store {
    pub(crate) fn rename_note(&mut self, note: &NoteId, title: &str) -> Result<(), CoreError> {
        self.change(|tx, _| {
            let title = trimmed_name(title, NOTE_TITLE)?;
            found(tx.execute(
                "UPDATE notes SET title = ?2 WHERE id = ?1",
                params![sessions::NoteId::from(*note).0, title],
            )?)
        })
    }

    pub(crate) fn delete_note(&mut self, note: &NoteId) -> Result<(), CoreError> {
        self.without_old_journal(|store| store.delete_rows(note))?;
        let _ = self.remove_audio_of_deleted_notes();
        let _ = self.remove_condemned_backups();
        let _ = self.rewrite_if_due();
        Ok(())
    }

    pub(super) fn rewrite_if_due(&mut self) -> Result<(), Fault> {
        let is_due: bool = self
            .conn
            .prepare_cached("SELECT EXISTS (SELECT 1 FROM rewrite_due)")?
            .query_row([], |row| row.get(0))?;
        if !is_due {
            return Ok(());
        }
        self.without_old_journal(|store| {
            fault_point(&store.conn)?;
            store.conn.execute_batch("VACUUM")?;
            store.attempt(|tx, _| {
                tx.execute("DELETE FROM rewrite_due", [])?;
                Ok(())
            })
        })
    }

    // Forced by SQLite: a store that stays locked keeps its finished journal, which has the old
    // content of every changed page. TRUNCATE empties it at the end of each transaction.
    fn without_old_journal<T, E: From<Fault>>(
        &mut self,
        work: impl FnOnce(&mut Self) -> Result<T, E>,
    ) -> Result<T, E> {
        self.set_journal("TRUNCATE")?;
        let result = work(self);
        let _truncate_is_as_safe = self.set_journal("DELETE");
        result
    }

    fn set_journal(&self, mode: &str) -> Result<(), Fault> {
        let set = self
            .conn
            .pragma_update_and_check(None, "journal_mode", mode, |_| Ok(()));
        Ok(set?)
    }

    fn delete_rows(&mut self, note: &NoteId) -> Result<(), CoreError> {
        let note = sessions::NoteId::from(*note).0;
        self.change(|tx, _| {
            let is_in_use = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM sessions
                     WHERE note_id = ?1 AND state IN ('preparing', 'recording', 'stopping'))",
                [&note],
                |row| row.get(0),
            )?;
            if is_in_use {
                return Err(Fault::Is(ErrorCode::NoteInUse));
            }
            tx.execute(
                "INSERT INTO removed_audio SELECT file FROM media
                 WHERE session_id IN (SELECT id FROM sessions WHERE note_id = ?1)",
                [&note],
            )?;
            tx.execute(
                "DELETE FROM media
                 WHERE session_id IN (SELECT id FROM sessions WHERE note_id = ?1)",
                [&note],
            )?;
            backups::condemn_older_backups(tx)?;
            fault_point(tx)?;
            tx.execute("DELETE FROM sessions WHERE note_id = ?1", [&note])?;
            found(tx.execute("DELETE FROM notes WHERE id = ?1", [&note])?)
        })
    }

    pub(super) fn remove_audio_of_deleted_notes(&mut self) -> Result<Vec<String>, Fault> {
        let files = self
            .conn
            .prepare_cached("SELECT file FROM removed_audio")?
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        if files.is_empty() {
            return Ok(files);
        }
        self.attempt(|tx, media| {
            let mut left = Vec::new();
            for file in files {
                fault_point(tx)?;
                if media.delete(&file).is_err() {
                    left.push(file);
                    continue;
                }
                tx.execute("DELETE FROM removed_audio WHERE file = ?1", [file])?;
            }
            Ok(left)
        })
    }

    pub(crate) fn keep_translations(
        &mut self,
        waiting: &mut Vec<Waiting>,
    ) -> Result<bool, CoreError> {
        let kept = self.change(|tx, _| {
            let kept = waiting.iter().map(|(session, it)| keep(tx, session, it));
            kept.collect::<Result<Vec<_>, _>>()
        })?;
        let mut waits = kept
            .iter()
            .map(|kept| matches!(kept, Kept::WaitsForItsWords));
        waiting.retain(|_| waits.next().unwrap_or_default());
        Ok(kept.iter().any(|kept| matches!(kept, Kept::Stored)))
    }

    pub(crate) fn titles(&self) -> Result<Vec<Found>, CoreError> {
        let read = || {
            let mut query = self.conn.prepare_cached(
                "SELECT id, title, created_at, project_id FROM notes
                 ORDER BY created_at DESC, rowid DESC",
            )?;
            let mut rows = query.query([])?;
            let mut titles = Vec::new();
            while let Some(row) = rows.next()? {
                let id = sessions::NoteId(row.get(0)?);
                titles.push(Found {
                    note: (&id).try_into().map_err(|_| Fault::Damaged)?,
                    title: UserText::from(row.get_ref(1)?.as_str().map_err(|_| Fault::Damaged)?),
                    created_at: row.get(2)?,
                    project: row.get(3)?,
                    title_matches: Vec::new(),
                    lines: Vec::new(),
                    has_more: false,
                });
            }
            Ok(titles)
        };
        read().map_err(read_error)
    }

    pub(crate) fn spoken(&self, note: &NoteId) -> Result<Vec<Spoken>, CoreError> {
        let read = || {
            let ids = self
                .conn
                .prepare_cached("SELECT id FROM sessions WHERE note_id = ?1 ORDER BY ordinal")?
                .query_map([sessions::NoteId::from(*note).0], |row| {
                    row.get(0).map(SessionId)
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            ids.iter()
                .map(|id| {
                    Ok(Spoken {
                        session: id.try_into().map_err(|_| Fault::Damaged)?,
                        segments: transcripts::segments(&self.conn, id)?,
                        translations: translations(&self.conn, id)?,
                    })
                })
                .collect::<Result<_, Fault>>()
        };
        read().map_err(read_error)
    }
}

pub(super) fn translations(
    conn: &Connection,
    session: &SessionId,
) -> Result<Vec<Translated>, Fault> {
    let place = |segment: i64, byte: i64| {
        let byte = usize::try_from(byte).map_err(|_| Fault::Damaged)?;
        Ok::<_, Fault>((SegmentId(segment.cast_unsigned()), byte))
    };
    let mut query = conn.prepare_cached(
        "SELECT segment, start, last_segment, stop, text FROM translations WHERE session_id = ?1",
    )?;
    let mut rows = query.query([&session.0])?;
    let mut translations = Vec::new();
    while let Some(row) = rows.next()? {
        translations.push(Translated {
            first: place(row.get(0)?, row.get(1)?)?,
            end: place(row.get(2)?, row.get(3)?)?,
            vietnamese: UserText::from(row.get_ref(4)?.as_str().map_err(|_| Fault::Damaged)?),
        });
    }
    Ok(translations)
}

fn keep(tx: &Transaction<'_>, session: &SessionId, it: &WholeTranslation) -> Result<Kept, Fault> {
    let goes_on: Option<bool> = tx
        .prepare_cached(
            "SELECT state IN ('preparing', 'recording', 'stopping') FROM sessions WHERE id = ?1",
        )?
        .query_row([&session.0], |row| row.get(0))
        .optional()?;
    let Some(goes_on) = goes_on else {
        return Ok(Kept::Dropped);
    };
    let mut places = Vec::new();
    for (index, part) in it.parts.iter().enumerate() {
        let Some(text) = text(tx, session, part)? else {
            return Ok(if goes_on {
                Kept::WaitsForItsWords
            } else {
                Kept::Dropped
            });
        };
        let Some(range) = captions::find(&text, part.english.as_str(), part.before) else {
            return Ok(Kept::Dropped);
        };
        let goes_on_before = index > 0 && !text[..range.start].trim().is_empty();
        let goes_on_after = index + 1 < it.parts.len() && !text[range.end..].trim().is_empty();
        if goes_on_before || goes_on_after {
            return Ok(Kept::Dropped);
        }
        places.push((frames(part.segment.0)?, range));
    }
    let (Some((first, start)), Some((last, end))) = (places.first(), places.last()) else {
        return Ok(Kept::Dropped);
    };
    let segments_from_first_to_last: isize = tx
        .prepare_cached(
            "SELECT count(*) FROM segments WHERE session_id = ?1 AND id BETWEEN ?2 AND ?3
                 AND source = (SELECT source FROM segments WHERE session_id = ?1 AND id = ?2)",
        )?
        .query_row(params![session.0, first, last], |row| row.get(0))?;
    if segments_from_first_to_last.cast_unsigned() != places.len() {
        return Ok(Kept::Dropped);
    }
    let place = |byte: usize| i64::try_from(byte).map_err(|_| Fault::Refused);
    let row = params![
        session.0,
        first,
        place(start.start)?,
        last,
        place(end.end)?,
        it.vietnamese.as_str()
    ];
    tx.prepare_cached(
        "DELETE FROM translations WHERE session_id = ?1
             AND (segment, start) < (?4, ?5) AND (last_segment, stop) > (?2, ?3)",
    )?
    .execute(&row[..5])?;
    one(tx
        .prepare_cached("INSERT INTO translations VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?
        .execute(row)?)?;
    Ok(Kept::Stored)
}

fn text(tx: &Transaction<'_>, session: &SessionId, part: &Part) -> Result<Option<String>, Fault> {
    Ok(tx
        .prepare_cached("SELECT text FROM segments WHERE session_id = ?1 AND id = ?2")?
        .query_row(params![session.0, frames(part.segment.0)?], |row| {
            row.get(0)
        })
        .optional()?)
}

pub(super) fn trimmed_name(name: &str, most: usize) -> Result<&str, Fault> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > most || name.contains(char::is_control) {
        return Err(Fault::Is(ErrorCode::NameInvalid));
    }
    Ok(name)
}

pub(super) fn found(changed: usize) -> Result<(), Fault> {
    if changed == 1 {
        Ok(())
    } else {
        Err(Fault::Is(ErrorCode::NotFound))
    }
}
