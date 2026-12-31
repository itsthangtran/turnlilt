//! Folders, titles, deleted notes, and the Vietnamese of stored sentences.

use rusqlite::types::{Assign, FromSql, FromSqlError, FromSqlResult, ToSql, ValueRef};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::notes::read_error;
use super::sessions::{self, Fault, SessionId, frames, one};
use super::{Store, backups, step, transcripts};
use crate::captions::{self, Part, WholeTranslation};
use crate::notes::{FOLDER_NAME, Folder, FolderId, Found, NOTE_TITLE, NoteId, Translated};
use crate::search::Spoken;
use crate::transcript::SegmentId;
use crate::{CoreError, ErrorCode, UserText};

impl ToSql for FolderId {
    fn to_sql(&self, target: Assign<'_>) -> rusqlite::Result<()> {
        format!("{:032x}", u128::from_be_bytes(self.0)).to_sql(target)
    }
}

impl FromSql for FolderId {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let id = u128::from_str_radix(value.as_str()?, 16);
        id.map(|id| Self(id.to_be_bytes()))
            .map_err(|_| FromSqlError::InvalidType)
    }
}

/// What became of a translation that was given to the store.
enum Kept {
    Stored,
    /// Its words are not stored yet.
    Waits,
    /// Its note is gone, or its words are not what was said.
    Dropped,
}

/// A translation on its way to the store, with its session.
pub(crate) type Waiting = (SessionId, WholeTranslation);

impl Store {
    pub(crate) fn folders(&self) -> Result<Vec<Folder>, CoreError> {
        let read = || {
            self.conn
                .prepare_cached("SELECT id, name FROM folders ORDER BY rowid")?
                .query_map([], |row| {
                    Ok(Folder {
                        id: row.get(0)?,
                        name: UserText::from(row.get_ref(1)?.as_str()?),
                    })
                })?
                .collect::<rusqlite::Result<_>>()
        };
        read().map_err(|error| read_error(error.into()))
    }

    pub(crate) fn create_folder(&mut self, name: &str) -> Result<FolderId, CoreError> {
        self.change(|tx, _| {
            let name = checked(name, FOLDER_NAME)?;
            is_free(tx, name, None)?;
            Ok(tx.query_row(
                "INSERT INTO folders (id, space_id, name)
                 SELECT lower(hex(randomblob(16))), id, ?1 FROM spaces ORDER BY rowid LIMIT 1
                 RETURNING id",
                [name],
                |row| row.get(0),
            )?)
        })
    }

    pub(crate) fn rename_folder(&mut self, id: FolderId, name: &str) -> Result<(), CoreError> {
        self.change(|tx, _| {
            let name = checked(name, FOLDER_NAME)?;
            is_free(tx, name, Some(id))?;
            found(tx.execute(
                "UPDATE folders SET name = ?2 WHERE id = ?1",
                params![id, name],
            )?)
        })
    }

    /// The table empties the place of its notes.
    pub(crate) fn delete_folder(&mut self, id: FolderId) -> Result<(), CoreError> {
        self.change(|tx, _| found(tx.execute("DELETE FROM folders WHERE id = ?1", [id])?))
    }

    pub(crate) fn move_note(
        &mut self,
        note: &NoteId,
        folder: Option<FolderId>,
    ) -> Result<(), CoreError> {
        self.change(|tx, _| {
            found(tx.execute(
                "UPDATE notes SET folder_id = ?2 WHERE id = ?1 AND (?2 IS NULL OR EXISTS (
                     SELECT 1 FROM folders
                     WHERE folders.id = ?2 AND folders.space_id = notes.space_id))",
                params![sessions::NoteId::from(*note).0, folder],
            )?)
        })
    }

    pub(crate) fn rename_note(&mut self, note: &NoteId, title: &str) -> Result<(), CoreError> {
        self.change(|tx, _| {
            let title = checked(title, NOTE_TITLE)?;
            found(tx.execute(
                "UPDATE notes SET title = ?2 WHERE id = ?1",
                params![sessions::NoteId::from(*note).0, title],
            )?)
        })
    }

    /// The rows go first, together with a list of the files. So a crash leaves the whole note or a
    /// deleted one whose files and old backups the next launch removes.
    pub(crate) fn delete_note(&mut self, note: &NoteId) -> Result<(), CoreError> {
        self.without_old_journal(|store| store.delete_rows(note))?;
        // The note is gone, whatever happens now. What stays is tried again.
        let _ = self.remove_audio();
        let _ = self.remove_backups();
        let _ = self.rewrite();
        Ok(())
    }

    /// Writes the whole file anew, once after the update from a version that did not overwrite what
    /// SQLite moved or deleted. Until then, copies of words can stay in unused parts of the file, also
    /// those of deleted notes. After an error or a crash the store is as before, and the next call
    /// tries again. Rows keep their order.
    pub(super) fn rewrite(&mut self) -> Result<(), Fault> {
        let is_due: bool = self
            .conn
            .prepare_cached("SELECT EXISTS (SELECT 1 FROM rewrite_due)")?
            .query_row([], |row| row.get(0))?;
        if !is_due {
            return Ok(());
        }
        self.without_old_journal(|store| {
            step(&store.conn)?;
            store.conn.execute_batch("VACUUM")?;
            store.attempt(|tx, _| {
                tx.execute("DELETE FROM rewrite_due", [])?;
                Ok(())
            })
        })
    }

    /// The locked store keeps its finished journal, which has the old content of every changed page.
    /// Here it is emptied at the end of each transaction.
    fn without_old_journal<T, E: From<Fault>>(
        &mut self,
        work: impl FnOnce(&mut Self) -> Result<T, E>,
    ) -> Result<T, E> {
        self.set_journal("TRUNCATE")?;
        let result = work(self);
        // Either mode is safe.
        let _ = self.set_journal("DELETE");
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
            backups::condemn(tx)?;
            step(tx)?;
            // Everything else of a session goes with its row.
            tx.execute("DELETE FROM sessions WHERE note_id = ?1", [&note])?;
            found(tx.execute("DELETE FROM notes WHERE id = ?1", [&note])?)
        })
    }

    /// Removes the files of deleted notes. Returns the names of those that are still there.
    pub(super) fn remove_audio(&mut self) -> Result<Vec<String>, Fault> {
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
                step(tx)?;
                if media.delete(&file).is_err() {
                    left.push(file);
                    continue;
                }
                tx.execute("DELETE FROM removed_audio WHERE file = ?1", [file])?;
            }
            Ok(left)
        })
    }

    /// Stores what it can, in order. The rest of `waiting` waits for words that are not stored yet.
    /// Returns whether something was stored. After an error everything still waits.
    pub(crate) fn keep_translations(
        &mut self,
        waiting: &mut Vec<Waiting>,
    ) -> Result<bool, CoreError> {
        let kept = self.change(|tx, _| {
            let kept = waiting.iter().map(|(session, it)| keep(tx, session, it));
            kept.collect::<Result<Vec<_>, _>>()
        })?;
        let mut waits = kept.iter().map(|kept| matches!(kept, Kept::Waits));
        waiting.retain(|_| waits.next().unwrap_or_default());
        Ok(kept.iter().any(|kept| matches!(kept, Kept::Stored)))
    }

    /// Every note without its lines, newest first, for a search.
    pub(crate) fn titles(&self) -> Result<Vec<Found>, CoreError> {
        let read = || {
            let mut query = self.conn.prepare_cached(
                "SELECT id, title, created_at, folder_id FROM notes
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
                    folder: row.get(3)?,
                    title_matches: Vec::new(),
                    lines: Vec::new(),
                    has_more: false,
                });
            }
            Ok(titles)
        };
        read().map_err(read_error)
    }

    /// The words of a note. None if it is gone by now.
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
            return Ok(if goes_on { Kept::Waits } else { Kept::Dropped });
        };
        let Some(range) = captions::find(&text, part.english.as_str(), part.before) else {
            return Ok(Kept::Dropped);
        };
        // A pause cut the sentence, so nothing else is on that side of a part.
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
    // So the segments of the source from the first to the last one are exactly its parts.
    let spanned: isize = tx
        .prepare_cached(
            "SELECT count(*) FROM segments WHERE session_id = ?1 AND id BETWEEN ?2 AND ?3
                 AND source = (SELECT source FROM segments WHERE session_id = ?1 AND id = ?2)",
        )?
        .query_row(params![session.0, first, last], |row| row.get(0))?;
    if spanned.cast_unsigned() != places.len() {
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

/// The name without the white space around it.
fn checked(name: &str, most: usize) -> Result<&str, Fault> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > most || name.contains(char::is_control) {
        return Err(Fault::Is(ErrorCode::NameInvalid));
    }
    Ok(name)
}

/// There is only one Space yet. SQLite itself ignores the case of English letters only.
fn is_free(tx: &Transaction<'_>, name: &str, except: Option<FolderId>) -> Result<(), Fault> {
    let name = name.to_lowercase();
    let mut query = tx.prepare_cached("SELECT name FROM folders WHERE id IS NOT ?1")?;
    let mut rows = query.query([except])?;
    while let Some(row) = rows.next()? {
        if row.get::<_, String>(0)?.to_lowercase() == name {
            return Err(Fault::Is(ErrorCode::NameTaken));
        }
    }
    Ok(())
}

fn found(changed: usize) -> Result<(), Fault> {
    if changed == 1 {
        Ok(())
    } else {
        Err(Fault::Is(ErrorCode::NotFound))
    }
}
