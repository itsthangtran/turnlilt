use std::collections::VecDeque;
use std::io;
use std::time::Duration;

use rusqlite::types::{Assign, FromSql, FromSqlError, FromSqlResult, ToSql, ValueRef};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use super::notes::AUDIO;
use super::{Store, fault_point};
use crate::audio::RING_SECONDS;
use crate::media::{self, AudioFile, Media};
use crate::notes::KeptAudio;
use crate::session::MissingAudio;
use crate::speech::NEAR_LOSS;
use crate::transcript::GapReason;
use crate::{CoreError, ErrorCode, Preferences};

pub(crate) type UnixMillis = i64;

const DAY_MILLIS: i64 = 24 * 60 * 60 * 1000;
const TOO_MUCH_UNHEARD_NS: i64 = 1_000_000_000;
const NEAR_NS: i64 = NEAR_LOSS.as_nanos() as i64;

const MOST_UNCOMMITTED_SECONDS: u64 = RING_SECONDS as u64;

macro_rules! stored_as_text {
    ($($(#[$meta:meta])* $vis:vis enum $name:ident { $($(#[$note:meta])* $variant:ident = $text:literal,)+ })+) => {$(
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        $vis enum $name { $($(#[$note])* $variant,)+ }

        impl $name {
            const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $text,)+ }
            }
        }

        impl ToSql for $name {
            fn to_sql(&self, target: Assign<'_>) -> rusqlite::Result<()> {
                self.as_str().to_sql(target)
            }
        }

        impl FromSql for $name {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
                match value.as_str()? {
                    $($text => Ok(Self::$variant),)+
                    _ => Err(FromSqlError::InvalidType),
                }
            }
        }
    )+};
}

stored_as_text! {
    /// How long new recordings keep their audio.
    pub enum KeepAudio {
        Off = "off",
        Days7 = "7_days",
        Days30 = "30_days",
        Days90 = "90_days",
        UntilDeleted = "until_deleted",
    }

    /// How large the captions are.
    #[derive(Default, PartialOrd, Ord)]
    pub enum TextSize {
        S = "s",
        #[default]
        M = "m",
        L = "l",
        XL = "xl",
    }

    /// How much of what is behind the panel its background covers, in percent. The text is always
    /// solid.
    #[derive(Default)]
    pub enum Opacity {
        #[default]
        Full = "100",
        Percent90 = "90",
        Percent80 = "80",
    }

    pub(crate) enum Source {
        Mic = "mic",
        System = "system",
    }

    enum Kind {
        Start = "start",
        Meeting = "meeting",
        Resume = "resume",
        Folder = "folder",
    }

    pub(crate) enum Outcome {
        Saved = "saved",
        Recoverable = "recoverable",
        WordsMissing = "words_missing",
        NothingTranscribed = "nothing_transcribed",
        Failed = "failed",
    }

    pub(crate) enum EndReason {
        Stopped = "stopped",
        Switched = "switched",
        InputsLost = "inputs_lost",
        SaveFailed = "save_failed",
        Slept = "slept",
        Quit = "quit",
        Interrupted = "interrupted",
    }
}

impl KeepAudio {
    const fn days(self) -> Option<i64> {
        match self {
            Self::Off | Self::UntilDeleted => None,
            Self::Days7 => Some(7),
            Self::Days30 => Some(30),
            Self::Days90 => Some(90),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SessionId(pub(super) String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NoteId(pub(super) String);

#[derive(Clone, Copy)]
pub(crate) enum Origin<'a> {
    Start { title: &'a str },
    SwitchMeeting { title: &'a str },
    Resume { note: &'a NoteId },
    SwitchFolder { note: &'a NoteId },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Attempt {
    pub(crate) session: SessionId,
    pub(crate) note: NoteId,
    pub(crate) keep_audio: KeepAudio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LossCause {
    Dropped,
    InputBack,
    InputAway,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Overflow {
    pub(crate) start_frame: u64,
    pub(crate) end_frame: u64,
    pub(crate) start_ns: i64,
    pub(crate) end_ns: i64,
    pub(crate) cause: LossCause,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Progress<'a> {
    pub(crate) source: Source,
    pub(crate) frame: u64,
    pub(crate) session_ns: i64,
    pub(crate) overflows: &'a [Overflow],
    pub(crate) samples: &'a [f32],
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct CaptureEnd<'a> {
    pub(crate) at: UnixMillis,
    pub(crate) reason: EndReason,
    pub(crate) cutoffs: &'a [(Source, u64)],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Finished {
    pub(crate) session: SessionId,
    pub(crate) outcome: Outcome,
    pub(crate) saved_ns: i64,
    pub(crate) audio: KeptAudio,
    pub(crate) missing: Vec<MissingAudio>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Recovery {
    pub(crate) sessions: Vec<Finished>,
    pub(crate) media_problems: Vec<String>,
    pub(crate) unlisted: Vec<AudioFile>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Expiry {
    pub(crate) deleted: usize,
    pub(crate) failed: Vec<String>,
}

pub(super) enum Fault {
    Refused,
    Write,
    Damaged,
    Is(ErrorCode),
}

impl From<rusqlite::Error> for Fault {
    fn from(error: rusqlite::Error) -> Self {
        use rusqlite::ErrorCode as Sqlite;
        match error.sqlite_error_code() {
            Some(Sqlite::ConstraintViolation) => Self::Refused,
            Some(
                Sqlite::ReadOnly
                | Sqlite::DiskFull
                | Sqlite::CannotOpen
                | Sqlite::SystemIoFailure
                | Sqlite::PermissionDenied,
            ) => Self::Write,
            None if matches!(error, rusqlite::Error::QueryReturnedNoRows) => Self::Refused,
            _ => Self::Damaged,
        }
    }
}

impl From<io::Error> for Fault {
    fn from(_: io::Error) -> Self {
        Self::Write
    }
}

impl From<Fault> for CoreError {
    fn from(fault: Fault) -> Self {
        Self::new(match fault {
            Fault::Refused => ErrorCode::RequestInvalid,
            Fault::Write | Fault::Damaged => ErrorCode::StoreWriteFailed,
            Fault::Is(code) => code,
        })
    }
}

impl Store {
    pub(crate) fn set_keep_audio(
        &mut self,
        keep_audio: KeepAudio,
    ) -> Result<(Preferences, bool), CoreError> {
        self.update(
            |old| old.keep_audio != keep_audio,
            |tx| {
                tx.execute(
                    "UPDATE preferences SET keep_audio = ?1, revision = revision + 1 WHERE id = 1",
                    [keep_audio],
                )
            },
        )
    }

    pub(crate) fn take_recovery(&mut self) -> Recovery {
        std::mem::take(&mut self.recovery)
    }

    pub(crate) fn has_audio(&self, name: &str) -> bool {
        !matches!(self.media.describe(name), Ok(None))
    }

    pub(crate) fn create_attempt(
        &mut self,
        origin: Origin,
        inputs: &[(Source, Option<&str>)],
        now: UnixMillis,
    ) -> Result<Attempt, CoreError> {
        self.change(|tx, _| {
            if inputs.is_empty() {
                return Err(Fault::Refused);
            }
            let (kind, note) = match origin {
                Origin::Start { title } => (Kind::Start, new_note(tx, title, now)?),
                Origin::SwitchMeeting { title } => (Kind::Meeting, new_note(tx, title, now)?),
                Origin::Resume { note } => (Kind::Resume, note.clone()),
                Origin::SwitchFolder { note } => (Kind::Folder, note.clone()),
            };
            let (session, keep_audio) = tx.query_row(
                "INSERT INTO sessions (id, note_id, ordinal, kind, state, keep_audio, started_at)
                 SELECT lower(hex(randomblob(16))), notes.id,
                     (SELECT coalesce(max(ordinal), 0) + 1 FROM sessions WHERE note_id = notes.id),
                     ?2, 'preparing', preferences.keep_audio, ?3
                 FROM notes, preferences WHERE notes.id = ?1
                 RETURNING id, keep_audio",
                params![note.0, kind, now],
                |row| Ok((SessionId(row.get(0)?), row.get(1)?)),
            )?;
            for (source, device) in inputs {
                tx.execute(
                    "INSERT INTO session_inputs (session_id, source, device_uid)
                     VALUES (?1, ?2, ?3)",
                    params![session.0, source, device],
                )?;
            }
            Ok(Attempt {
                session,
                note,
                keep_audio,
            })
        })
    }

    pub(crate) fn delete_attempt(&mut self, session: &SessionId) -> Result<(), CoreError> {
        self.change(|tx, _| delete_attempt(tx, session))
    }

    pub(crate) fn begin_recording(
        &mut self,
        session: &SessionId,
        opened: &[(Source, u32)],
        transcript: bool,
        now: UnixMillis,
    ) -> Result<(), CoreError> {
        let mut created = Vec::new();
        let result = self.change(|tx, media| {
            if opened.is_empty() {
                return Err(Fault::Refused);
            }
            let keep_audio: KeepAudio = tx.query_row(
                "UPDATE sessions SET state = 'recording', started_at = ?2
                 WHERE id = ?1 AND state = 'preparing' RETURNING keep_audio",
                params![session.0, now],
                |row| row.get(0),
            )?;
            for (source, rate) in opened {
                one(tx.execute(
                    "UPDATE session_inputs SET rate = ?3 WHERE session_id = ?1 AND source = ?2",
                    params![session.0, source, rate],
                )?)?;
                if keep_audio == KeepAudio::Off {
                    continue;
                }
                let file = media::file_name(&session.0, source.as_str());
                created.push(file.clone());
                media.create_durably(&file, *rate)?;
                fault_point(tx)?;
                tx.execute(
                    "INSERT INTO media (session_id, source, file) VALUES (?1, ?2, ?3)",
                    params![session.0, source, file],
                )?;
            }
            tx.execute(
                "INSERT INTO gaps (session_id, source, start_frame, start_ns, reason)
                 SELECT session_id, source, 0, 0, 'not_opened' FROM session_inputs
                 WHERE session_id = ?1 AND rate IS NULL",
                [&session.0],
            )?;
            tx.execute(
                "UPDATE session_inputs SET cutoff = 0, end_reason = 'not_opened'
                 WHERE session_id = ?1 AND rate IS NULL",
                [&session.0],
            )?;
            if transcript {
                tx.execute(
                    "UPDATE session_inputs SET transcribed = 0 WHERE session_id = ?1",
                    [&session.0],
                )?;
            }
            Ok(())
        });
        if result.is_err() {
            for file in &created {
                let _ = self.media.delete_empty(file);
            }
        }
        result
    }

    pub(crate) fn commit_progress(
        &mut self,
        session: &SessionId,
        progress: &[Progress],
    ) -> Result<(), CoreError> {
        self.change(|tx, media| {
            for part in progress {
                commit_part(tx, media, session, part)?;
            }
            Ok(())
        })
    }

    pub(crate) fn end_input(
        &mut self,
        session: &SessionId,
        source: Source,
        cutoff: u64,
        gap: (u64, i64),
    ) -> Result<(), CoreError> {
        self.change(|tx, _| {
            let (cutoff, start) = (frames(cutoff)?, frames(gap.0)?);
            if start > cutoff {
                return Err(Fault::Refused);
            }
            one(tx.execute(
                "UPDATE session_inputs SET cutoff = ?3, end_reason = 'device'
                 WHERE session_id = ?1 AND source = ?2 AND cutoff IS NULL AND committed <= ?3
                     AND (SELECT state FROM sessions WHERE id = ?1) = 'recording'",
                params![session.0, source, cutoff],
            )?)?;
            tx.execute(
                "INSERT INTO gaps (session_id, source, start_frame, start_ns, reason)
                 VALUES (?1, ?2, ?3, ?4, 'device')",
                params![session.0, source, start, gap.1],
            )?;
            Ok(())
        })
    }

    pub(crate) fn stop(&mut self, session: &SessionId, end: &CaptureEnd) -> Result<(), CoreError> {
        self.change(|tx, _| stop(tx, session, end))
    }

    pub(crate) fn finalize(
        &mut self,
        session: &SessionId,
        end: &CaptureEnd,
        incomplete: bool,
    ) -> Result<(Finished, Vec<String>), CoreError> {
        let (finished, settled) = self.change(|tx, media| {
            stop(tx, session, end)?;
            let outcome = finish(tx, session, incomplete)?;
            let settled = settle_media(tx, media, Some(session))?;
            Ok((finished(tx, session, outcome)?, settled))
        })?;
        for file in &settled.files {
            self.media.close(file);
        }
        for file in &settled.without_audio {
            let _ = self.media.delete_empty(file);
        }
        Ok((finished, settled.problems))
    }

    pub(crate) fn kept_audio(&self, session: &SessionId) -> KeptAudio {
        let rows = || {
            self.conn
                .prepare(
                    "SELECT source, file, frames FROM media WHERE session_id = ?1 AND frames > 0",
                )?
                .query_map([&session.0], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                })?
                .collect::<rusqlite::Result<Vec<(Source, String, i64)>>>()
        };
        let Ok(rows) = rows() else {
            return KeptAudio::Unavailable;
        };
        let is_there = |file: &str, frames| matches!(self.media.frames(file), Ok(Some(found)) if found.cast_signed() >= frames);
        let mut gone = rows
            .iter()
            .filter(|(_, file, frames)| !is_there(file, *frames))
            .map(|(source, ..)| *source);
        match (gone.next(), rows.len()) {
            (_, 0) => KeptAudio::NotKept,
            (None, _) => KeptAudio::Kept,
            (Some(source), 2) if gone.next().is_none() => KeptAudio::Partly {
                missing: source.into(),
            },
            _ => KeptAudio::Unavailable,
        }
    }

    pub(crate) fn expire_media(&mut self, now: UnixMillis) -> Result<Expiry, CoreError> {
        let mut expiry = self.change(|tx, media| {
            let due = tx
                .prepare("SELECT file FROM media WHERE state <> 'deleted' AND expires_at <= ?1")?
                .query_map([now], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?;
            let mut expiry = Expiry::default();
            for file in due {
                fault_point(tx)?;
                if media.delete(&file).is_err() {
                    expiry.failed.push(file);
                    continue;
                }
                tx.execute("UPDATE media SET state = 'deleted' WHERE file = ?1", [file])?;
                expiry.deleted += 1;
            }
            Ok(expiry)
        })?;
        expiry.failed.extend(self.remove_audio_of_deleted_notes()?);
        let _ = self.remove_condemned_backups();
        let _ = self.rewrite_if_due();
        Ok(expiry)
    }

    pub(super) fn recover(&mut self) -> Result<(), Fault> {
        let mut recovery = self.attempt(|tx, media| {
            for session in in_state(tx, "SELECT id FROM sessions WHERE state = 'preparing'")? {
                delete_attempt(tx, &session)?;
            }
            let mut recovery = Recovery::default();
            let mut ended = Vec::new();
            let open = "SELECT id FROM sessions WHERE state IN ('recording', 'stopping')";
            for session in in_state(tx, open)? {
                tx.execute(
                    "UPDATE sessions SET end_reason = coalesce(end_reason, ?2),
                         ended_at = coalesce(ended_at, started_at + coalesce(
                             (SELECT max(session_ns) FROM clock_marks WHERE session_id = ?1), 0
                         ) / 1000000)
                     WHERE id = ?1",
                    params![session.0, EndReason::Interrupted],
                )?;
                tx.execute(
                    "UPDATE session_inputs SET end_reason = ?2
                     WHERE session_id = ?1 AND end_reason IS NULL",
                    params![session.0, EndReason::Interrupted],
                )?;
                let outcome = finish(tx, &session, true)?;
                ended.push((session, outcome));
            }
            let settled = settle_media(tx, media, None)?;
            for (session, outcome) in ended {
                recovery.sessions.push(finished(tx, &session, outcome)?);
            }
            recovery.media_problems = settled.problems;
            recovery.unlisted = settled.longer_than_their_row;
            Ok(recovery)
        })?;
        self.remove_audio_of_deleted_notes()?;
        let _ = self.remove_condemned_backups();
        self.settle_files_without_a_row(&mut recovery)?;
        self.recovery = recovery;
        let _ = self.rewrite_if_due();
        Ok(())
    }

    fn settle_files_without_a_row(&mut self, recovery: &mut Recovery) -> Result<(), Fault> {
        let Ok(names) = self.media.names() else {
            recovery.media_problems.push(media::MEDIA_DIR.to_owned());
            return Ok(());
        };
        for name in names {
            let query = "SELECT state = 'deleted' FROM media WHERE file = ?1
                 UNION ALL SELECT 1 FROM removed_audio WHERE file = ?1";
            let deleted: Option<bool> = self
                .conn
                .query_row(query, [&name], |row| row.get(0))
                .optional()?;
            let gone = match deleted {
                Some(false) => continue,
                Some(true) => self.media.delete(&name).map(|()| true),
                None => self.media.delete_empty(&name),
            };
            match gone.and_then(|gone| {
                if gone {
                    Ok(None)
                } else {
                    self.media.describe(&name)
                }
            }) {
                Ok(audio) => recovery.unlisted.extend(audio),
                Err(_) => recovery.media_problems.push(name),
            }
        }
        Ok(())
    }

    pub(super) fn change<T>(
        &mut self,
        work: impl FnOnce(&Transaction<'_>, &mut Media) -> Result<T, Fault>,
    ) -> Result<T, CoreError> {
        Ok(self.attempt(work)?)
    }

    pub(super) fn attempt<T>(
        &mut self,
        work: impl FnOnce(&Transaction<'_>, &mut Media) -> Result<T, Fault>,
    ) -> Result<T, Fault> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        fault_point(&tx)?;
        let value = work(&tx, &mut self.media)?;
        fault_point(&tx)?;
        tx.commit()?;
        Ok(value)
    }
}

fn new_note(tx: &Transaction<'_>, title: &str, now: UnixMillis) -> Result<NoteId, Fault> {
    Ok(tx.query_row(
        "INSERT INTO notes (id, space_id, title, created_at, project_id)
         SELECT lower(hex(randomblob(16))), spaces.id, ?1, ?2, chosen_project
         FROM spaces, preferences ORDER BY spaces.rowid LIMIT 1
         RETURNING id",
        params![title, now],
        |row| row.get(0).map(NoteId),
    )?)
}

fn delete_attempt(tx: &Transaction<'_>, session: &SessionId) -> Result<(), Fault> {
    let note: String = tx.query_row(
        "DELETE FROM sessions WHERE id = ?1 AND state = 'preparing' RETURNING note_id",
        [&session.0],
        |row| row.get(0),
    )?;
    tx.execute(
        "DELETE FROM notes
         WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM sessions WHERE note_id = ?1)",
        [note],
    )?;
    Ok(())
}

fn commit_part(
    tx: &Transaction<'_>,
    media: &mut Media,
    session: &SessionId,
    part: &Progress,
) -> Result<(), Fault> {
    let frame = frames(part.frame)?;
    let (committed, file): (i64, Option<(String, i64)>) = tx
        .prepare_cached(
            "SELECT committed, file, frames
             FROM session_inputs LEFT JOIN media USING (session_id, source)
             WHERE session_id = ?1 AND source = ?2 AND rate IS NOT NULL AND committed <= ?3
                 AND (cutoff IS NULL OR cutoff >= ?3)
                 AND (SELECT state FROM sessions WHERE id = ?1) IN ('recording', 'stopping')",
        )?
        .query_row(params![session.0, part.source, frame], |row| {
            let file: Option<String> = row.get(1)?;
            let file = file.map(|file| Ok::<_, rusqlite::Error>((file, row.get(2)?)));
            Ok((row.get(0)?, file.transpose()?))
        })?;
    let mut mark = tx.prepare_cached(
        "INSERT INTO clock_marks (session_id, source, frame, session_ns)
         VALUES (?1, ?2, ?3, ?4) ON CONFLICT DO NOTHING",
    )?;
    for lost in part.overflows {
        let (start, end) = (frames(lost.start_frame)?, frames(lost.end_frame)?);
        let (reason, has_end) = match lost.cause {
            LossCause::Dropped => (GapReason::AudioLost, true),
            LossCause::InputBack => (GapReason::InputLost, true),
            LossCause::InputAway => (GapReason::InputLost, false),
        };
        let stored_end = has_end.then_some(end);
        let stored_ns = has_end.then_some(lost.end_ns);
        let known = tx
            .prepare_cached(
                "SELECT 1 FROM gaps WHERE session_id = ?1 AND source = ?2 AND start_frame = ?3
                     AND end_frame IS ?4 AND start_ns = ?5 AND end_ns IS ?6 AND reason = ?7",
            )?
            .exists(params![
                session.0,
                part.source,
                start,
                stored_end,
                lost.start_ns,
                stored_ns,
                reason
            ])?;
        if known {
            continue;
        }
        if start < committed || end < start || (start < frame && end > frame) {
            return Err(Fault::Refused);
        }
        tx.execute(
            "INSERT INTO gaps
                 (session_id, source, start_frame, end_frame, start_ns, end_ns, reason)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                session.0,
                part.source,
                start,
                stored_end,
                lost.start_ns,
                stored_ns,
                reason
            ],
        )?;
        mark.execute(params![session.0, part.source, end, lost.end_ns])?;
    }
    if frame == committed {
        return Ok(());
    }
    mark.execute(params![session.0, part.source, frame, part.session_ns])?;
    if let Some((file, kept)) = file {
        let lost: i64 = tx.query_row(
            "SELECT coalesce(sum(end_frame - start_frame), 0) FROM gaps
             WHERE session_id = ?1 AND source = ?2 AND start_frame >= ?3 AND end_frame <= ?4",
            params![session.0, part.source, committed, frame],
            |row| row.get(0),
        )?;
        let accepted = frame - committed - lost;
        if i64::try_from(part.samples.len()) != Ok(accepted) {
            return Err(Fault::Refused);
        }
        let at = u64::try_from(kept).map_err(|_| Fault::Write)?;
        media.write_durably(&file, at, part.samples)?;
        fault_point(tx)?;
        tx.execute(
            "UPDATE media SET frames = ?2 WHERE file = ?1",
            params![file, kept + accepted],
        )?;
    }
    tx.execute(
        "UPDATE session_inputs SET committed = ?3 WHERE session_id = ?1 AND source = ?2",
        params![session.0, part.source, frame],
    )?;
    Ok(())
}

fn stop(tx: &Transaction<'_>, session: &SessionId, end: &CaptureEnd) -> Result<(), Fault> {
    let stopped = tx.execute(
        "UPDATE sessions SET state = 'stopping', ended_at = ?2, end_reason = ?3
         WHERE id = ?1 AND state = 'recording'",
        params![session.0, end.at, end.reason],
    )?;
    if stopped == 0 {
        return Ok(tx.query_row(
            "SELECT 1 FROM sessions WHERE id = ?1 AND state = 'stopping'",
            [&session.0],
            |_| Ok(()),
        )?);
    }
    for (source, cutoff) in end.cutoffs {
        tx.execute(
            "UPDATE session_inputs SET cutoff = ?3, end_reason = 'stopped'
             WHERE session_id = ?1 AND source = ?2 AND cutoff IS NULL",
            params![session.0, source, frames(*cutoff)?],
        )?;
    }
    Ok(())
}

pub(super) const SAVED_NS: &str =
    "iif(sessions.state IN ('failed', 'nothing_transcribed'), 0, coalesce(
    (SELECT min(start_ns) FROM (
        SELECT session_id, start_ns, reason FROM gaps
        UNION ALL SELECT session_id, start_ns, reason FROM transcript_gaps
            WHERE sessions.state <> 'words_missing' AND sessions.keep_audio = 'off')
     WHERE session_id = sessions.id AND reason = 'interrupted'),
    (SELECT max((
        SELECT session_ns FROM clock_marks AS mark
        WHERE mark.session_id = input.session_id AND mark.source = input.source
            AND mark.frame <= input.committed
        ORDER BY frame DESC, session_ns DESC LIMIT 1))
     FROM session_inputs AS input WHERE input.session_id = sessions.id),
    0))";

fn finish(tx: &Transaction<'_>, session: &SessionId, incomplete: bool) -> Result<Outcome, Fault> {
    type Input = (Source, i64, Option<i64>, Option<i64>);
    let inputs = tx
        .prepare(
            "SELECT source, committed, cutoff, transcribed
             FROM session_inputs WHERE session_id = ?1",
        )?
        .query_map([&session.0], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?
        .collect::<rusqlite::Result<Vec<Input>>>()?;
    let mut audio_missing = incomplete;
    let mut words_missing = too_much_unheard(tx, session)?;
    for (source, committed, cutoff, transcribed) in &inputs {
        if *cutoff != Some(*committed) {
            audio_missing = true;
            tx.execute(
                "INSERT INTO gaps (session_id, source, start_frame, end_frame, start_ns, reason)
                 VALUES (?1, ?2, ?3, ?4, coalesce((
                     SELECT max(session_ns) FROM clock_marks
                     WHERE session_id = ?1 AND source = ?2 AND frame <= ?3), 0), 'interrupted')",
                params![session.0, source, committed, cutoff],
            )?;
        }
        if transcribed.is_some() && transcribed != cutoff {
            words_missing = true;
            tx.execute(
                "INSERT INTO transcript_gaps
                     (session_id, source, start_frame, end_frame, start_ns, reason)
                 SELECT ?1, ?2, ?3, ?4, coalesce(max(ns), 0), 'interrupted' FROM (
                     SELECT session_ns AS ns FROM clock_marks
                     WHERE session_id = ?1 AND source = ?2 AND frame <= ?3
                     UNION ALL
                     SELECT end_ns FROM segments WHERE session_id = ?1 AND source = ?2
                     UNION ALL
                     SELECT end_ns FROM transcript_gaps WHERE session_id = ?1 AND source = ?2)",
                params![session.0, source, transcribed, cutoff],
            )?;
        }
    }
    let (any, unheard): (bool, bool) = tx.query_row(
        "SELECT CASE WHEN keep_audio = 'off'
                 AND EXISTS (SELECT 1 FROM session_inputs
                             WHERE session_id = ?1 AND transcribed IS NOT NULL)
             THEN EXISTS (SELECT 1 FROM segments WHERE session_id = ?1)
             ELSE EXISTS (SELECT 1 FROM session_inputs WHERE session_id = ?1 AND committed > 0)
         END, EXISTS (SELECT 1 FROM transcript_gaps WHERE session_id = ?1)
         FROM sessions WHERE id = ?1",
        [&session.0],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let outcome = match (audio_missing, any) {
        (true, true) => Outcome::Recoverable,
        (true, false) => Outcome::Failed,
        (false, false) if unheard => Outcome::NothingTranscribed,
        (false, _) if words_missing => Outcome::WordsMissing,
        (false, _) => Outcome::Saved,
    };
    let (ended_at, keep_audio): (i64, KeepAudio) = tx.query_row(
        "UPDATE sessions SET state = ?2 WHERE id = ?1 RETURNING ended_at, keep_audio",
        params![session.0, outcome],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    tx.execute(
        "UPDATE media SET expires_at = ?2 WHERE session_id = ?1",
        params![
            session.0,
            keep_audio.days().map(|days| ended_at + days * DAY_MILLIS)
        ],
    )?;
    Ok(outcome)
}

fn too_much_unheard(tx: &Transaction<'_>, session: &SessionId) -> Result<bool, Fault> {
    Ok(tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM (
             SELECT source,
                 end_ns - max(start_ns, coalesce(max(end_ns) OVER earlier, start_ns)) AS ns
             FROM transcript_gaps WHERE session_id = ?1 AND reason <> 'interrupted'
             WINDOW earlier AS (PARTITION BY source ORDER BY start_ns
                 ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING))
         WHERE ns > 0 GROUP BY source HAVING sum(ns) >= ?2)",
        params![session.0, TOO_MUCH_UNHEARD_NS],
        |row| row.get(0),
    )?)
}

fn finished(
    tx: &Transaction<'_>,
    session: &SessionId,
    outcome: Outcome,
) -> Result<Finished, Fault> {
    let (saved_ns, audio) = tx.query_row(
        &format!("SELECT {SAVED_NS}, {AUDIO} FROM sessions WHERE id = ?1"),
        [&session.0],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(Finished {
        session: session.clone(),
        outcome,
        saved_ns,
        audio,
        missing: missing_audio(tx, session)?,
    })
}

pub(super) fn missing_audio(
    conn: &Connection,
    session: &SessionId,
) -> Result<Vec<MissingAudio>, Fault> {
    let gaps = conn
        .prepare_cached(
            "SELECT source, start_ns, end_ns,
                 committed = 0 OR (start_frame = 0 AND end_frame IS NULL)
             FROM gaps JOIN session_inputs USING (session_id, source)
             WHERE session_id = ?1 AND reason IN ('overflow', 'device', 'not_opened')
             ORDER BY source, start_ns",
        )?
        .query_map([&session.0], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?
        .collect::<rusqlite::Result<Vec<(Source, i64, Option<i64>, bool)>>>()?;
    if gaps.is_empty() {
        return Ok(Vec::new());
    }
    let heard: i64 = conn
        .prepare_cached(
            "SELECT coalesce(max((
                 SELECT session_ns FROM clock_marks AS mark
                 WHERE mark.session_id = input.session_id AND mark.source = input.source
                 ORDER BY frame DESC, session_ns DESC LIMIT 1)), 0)
             FROM session_inputs AS input WHERE session_id = ?1",
        )?
        .query_row([&session.0], |row| row.get(0))?;
    let ends = gaps.iter().map(|&(_, start, end, _)| end.unwrap_or(start));
    let last = ends.fold(heard, i64::max);
    let mut missing = Vec::new();
    for source in [Source::Mic, Source::System] {
        let (mut length, mut most_at_once, mut counted, mut whole) = (0, 0, 0, false);
        let (mut near, mut at_once) = (VecDeque::new(), 0);
        for &(_, start, end, nothing) in gaps.iter().filter(|gap| gap.0 == source) {
            let end = end.unwrap_or(last);
            let more = (end - start.max(counted)).max(0);
            length += more;
            counted = end.max(counted);
            near.push_back((start, more));
            at_once += more;
            while let Some((_, old)) = near.pop_front_if(|it| start - it.0 >= NEAR_NS) {
                at_once -= old;
            }
            most_at_once = most_at_once.max(at_once);
            whole |= nothing;
        }
        if length > 0 {
            missing.push(MissingAudio {
                source: source.into(),
                length: Duration::from_nanos(length.cast_unsigned()),
                most_at_once: Duration::from_nanos(most_at_once.cast_unsigned()),
                whole,
            });
        }
    }
    Ok(missing)
}

#[derive(Default)]
struct Settled {
    files: Vec<String>,
    without_audio: Vec<String>,
    longer_than_their_row: Vec<AudioFile>,
    problems: Vec<String>,
}

fn settle_media(
    tx: &Transaction<'_>,
    media: &Media,
    session: Option<&SessionId>,
) -> Result<Settled, Fault> {
    let rows = tx
        .prepare(
            "SELECT file, frames, rate, state FROM media
             JOIN session_inputs USING (session_id, source)
             WHERE media.state <> 'deleted' AND (?1 IS NULL OR session_id = ?1)",
        )?
        .query_map([session.map(|session| &session.0)], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?
        .collect::<rusqlite::Result<Vec<(String, i64, u32, String)>>>()?;
    let mut settled = Settled::default();
    for (file, kept, rate, state) in rows {
        fault_point(tx)?;
        let kept = u64::try_from(kept).map_err(|_| Fault::Damaged)?;
        settled.files.push(file.clone());
        let Ok(found) = media.frames(&file) else {
            settled.problems.push(file);
            continue;
        };
        if kept == 0 && found.unwrap_or(0) == 0 {
            tx.execute("DELETE FROM media WHERE file = ?1", [&file])?;
            settled.without_audio.push(file);
            continue;
        }
        let now = if found.is_some_and(|found| found >= kept) {
            "retained"
        } else {
            "unavailable"
        };
        if now != state {
            tx.execute(
                "UPDATE media SET state = ?2 WHERE file = ?1",
                params![file, now],
            )?;
        }
        let expected = match kept {
            0 => 0,
            _ => kept + MOST_UNCOMMITTED_SECONDS * u64::from(rate),
        };
        if found.is_some_and(|found| found > expected) {
            match media.describe(&file) {
                Ok(audio) => settled.longer_than_their_row.extend(audio),
                Err(_) => settled.problems.push(file),
            }
        }
    }
    Ok(settled)
}

fn in_state(tx: &Transaction<'_>, query: &str) -> Result<Vec<SessionId>, Fault> {
    Ok(tx
        .prepare(query)?
        .query_map([], |row| row.get(0).map(SessionId))?
        .collect::<rusqlite::Result<_>>()?)
}

pub(super) fn frames(count: u64) -> Result<i64, Fault> {
    i64::try_from(count).map_err(|_| Fault::Refused)
}

pub(super) fn one(changed: usize) -> Result<(), Fault> {
    if changed == 1 {
        Ok(())
    } else {
        Err(Fault::Refused)
    }
}
