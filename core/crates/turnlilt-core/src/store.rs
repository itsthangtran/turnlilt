mod backups;
mod ids;
mod library;
mod notes;
mod sessions;
mod transcripts;

use std::fs::{self, OpenOptions};
use std::path::Path;

use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior, params};

use crate::media::{Media, sync_dir};
use crate::{
    CaptionStyle, CoreError, ErrorCode, PanelPlacement, Preferences, RelativeBounds, Shortcut,
};
pub(crate) use library::Waiting;
pub(crate) use sessions::{
    CaptureEnd, EndReason, LossCause, Origin, Outcome, Overflow, Progress, SessionId, Source,
    UnixMillis,
};
use sessions::{Fault, Recovery};
pub use sessions::{KeepAudio, Opacity, TextSize};

pub const DATABASE_FILE: &str = "turnlilt.sqlite3";
/// The store as it was before the version 2 migration. Kept for recovery until a note is deleted,
/// never read by the app.
/// When the name is taken by something else, a number follows it: `.v1-backup-2`.
/// The backup of a later version has its number in the name instead.
pub const V1_BACKUP_FILE: &str = "turnlilt.sqlite3.v1-backup";
const SCHEMA_VERSION: i64 = 6;

const CREATE_V2: &str = "
    CREATE TABLE panel_bounds (
        display TEXT PRIMARY KEY,
        left REAL NOT NULL,
        top REAL NOT NULL,
        width REAL NOT NULL,
        height REAL NOT NULL
    );
    CREATE TABLE preferences (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        preferred_display TEXT REFERENCES panel_bounds (display),
        hide_shortcut TEXT,
        revision INTEGER NOT NULL
    );";

/// Runs on a version 2 store, new or migrated, so that both end up with the same tables.
/// Times are milliseconds since 1970, or nanoseconds since the start of the recording (`_ns`).
/// Frames are offsets within one source. A gap without an end lasts until the session ends.
const UPGRADE_TO_V3: &str = "
    ALTER TABLE preferences ADD COLUMN keep_audio TEXT NOT NULL DEFAULT 'off';
    CREATE TABLE spaces (
        id TEXT PRIMARY KEY NOT NULL,
        name TEXT NOT NULL
    );
    INSERT INTO spaces VALUES (lower(hex(randomblob(16))), 'Personal');
    CREATE TABLE notes (
        id TEXT PRIMARY KEY NOT NULL,
        space_id TEXT NOT NULL REFERENCES spaces (id),
        title TEXT NOT NULL,
        created_at INTEGER NOT NULL
    );
    CREATE TABLE sessions (
        id TEXT PRIMARY KEY NOT NULL,
        note_id TEXT NOT NULL REFERENCES notes (id),
        ordinal INTEGER NOT NULL,
        kind TEXT NOT NULL,
        state TEXT NOT NULL,
        keep_audio TEXT NOT NULL,
        started_at INTEGER NOT NULL,
        ended_at INTEGER,
        end_reason TEXT,
        UNIQUE (note_id, ordinal)
    );
    CREATE TABLE session_inputs (
        session_id TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
        source TEXT NOT NULL,
        device_uid TEXT,
        rate INTEGER CHECK (rate > 0),
        cutoff INTEGER,
        committed INTEGER NOT NULL DEFAULT 0 CHECK (committed >= 0),
        end_reason TEXT,
        PRIMARY KEY (session_id, source),
        CHECK (committed <= cutoff)
    );
    CREATE TABLE gaps (
        session_id TEXT NOT NULL,
        source TEXT NOT NULL,
        start_frame INTEGER NOT NULL,
        end_frame INTEGER CHECK (end_frame >= start_frame),
        start_ns INTEGER NOT NULL,
        end_ns INTEGER CHECK (end_ns >= start_ns),
        reason TEXT NOT NULL,
        FOREIGN KEY (session_id, source) REFERENCES session_inputs ON DELETE CASCADE
    );
    CREATE INDEX gaps_by_input ON gaps (session_id, source, start_frame);
    CREATE TABLE clock_marks (
        session_id TEXT NOT NULL,
        source TEXT NOT NULL,
        frame INTEGER NOT NULL,
        session_ns INTEGER NOT NULL,
        PRIMARY KEY (session_id, source, frame, session_ns),
        FOREIGN KEY (session_id, source) REFERENCES session_inputs ON DELETE CASCADE
    ) WITHOUT ROWID;
    -- The file holds the first `frames` accepted frames. Gaps are left out, not filled.
    CREATE TABLE media (
        session_id TEXT NOT NULL,
        source TEXT NOT NULL,
        file TEXT NOT NULL UNIQUE,
        state TEXT NOT NULL DEFAULT 'retained',
        frames INTEGER NOT NULL DEFAULT 0 CHECK (frames >= 0),
        expires_at INTEGER,
        PRIMARY KEY (session_id, source),
        FOREIGN KEY (session_id, source) REFERENCES session_inputs
    );";

/// Every frame of a source before `transcribed` is in a segment, in a gap or quiet. NULL means that
/// the session has no transcript. Media rows are not involved, so words outlive the audio.
const UPGRADE_TO_V4: &str = "
    ALTER TABLE session_inputs ADD COLUMN transcribed INTEGER CHECK (transcribed <= committed);
    CREATE TABLE segments (
        session_id TEXT NOT NULL,
        id INTEGER NOT NULL,
        source TEXT NOT NULL,
        revision INTEGER NOT NULL,
        start_frame INTEGER NOT NULL,
        end_frame INTEGER NOT NULL CHECK (end_frame > start_frame),
        start_ns INTEGER NOT NULL,
        end_ns INTEGER NOT NULL CHECK (end_ns >= start_ns),
        text TEXT NOT NULL,
        language TEXT,
        PRIMARY KEY (session_id, id),
        FOREIGN KEY (session_id, source) REFERENCES session_inputs ON DELETE CASCADE
    );
    -- Audio that has no words. Audio that is missing itself is in `gaps`.
    CREATE TABLE transcript_gaps (
        session_id TEXT NOT NULL,
        source TEXT NOT NULL,
        start_frame INTEGER NOT NULL,
        end_frame INTEGER CHECK (end_frame >= start_frame),
        start_ns INTEGER NOT NULL,
        end_ns INTEGER CHECK (end_ns >= start_ns),
        reason TEXT NOT NULL,
        FOREIGN KEY (session_id, source) REFERENCES session_inputs ON DELETE CASCADE
    );
    CREATE INDEX transcript_gaps_by_input ON transcript_gaps (session_id, source);";

/// How the captions look.
const UPGRADE_TO_V5: &str = "
    ALTER TABLE preferences ADD COLUMN caption_size TEXT NOT NULL DEFAULT 'm';
    ALTER TABLE preferences ADD COLUMN caption_opacity TEXT NOT NULL DEFAULT '100';
    ALTER TABLE preferences ADD COLUMN show_vietnamese INTEGER NOT NULL DEFAULT 1
        CHECK (show_vietnamese IN (0, 1));";

/// Folders, and the Vietnamese of stored sentences. A translation begins at a byte of its first
/// segment and stops before a byte of its last one. The words of a segment never change.
const UPGRADE_TO_V6: &str = "
    CREATE TABLE folders (
        id TEXT PRIMARY KEY NOT NULL,
        space_id TEXT NOT NULL REFERENCES spaces (id),
        name TEXT NOT NULL
    );
    ALTER TABLE notes ADD COLUMN folder_id TEXT REFERENCES folders (id) ON DELETE SET NULL;
    CREATE TABLE translations (
        session_id TEXT NOT NULL,
        segment INTEGER NOT NULL,
        start INTEGER NOT NULL CHECK (start >= 0),
        last_segment INTEGER NOT NULL,
        stop INTEGER NOT NULL,
        text TEXT NOT NULL,
        PRIMARY KEY (session_id, segment, start),
        FOREIGN KEY (session_id, segment) REFERENCES segments ON DELETE CASCADE,
        CHECK ((segment, start) < (last_segment, stop))
    ) WITHOUT ROWID;
    -- Files of deleted notes that may still be there.
    CREATE TABLE removed_audio (file TEXT PRIMARY KEY NOT NULL) WITHOUT ROWID;
    -- Backups of versions before this one have a deleted note and must go.
    CREATE TABLE removed_backups (before INTEGER PRIMARY KEY NOT NULL);
    -- Earlier versions left copies of words in unused parts of the file. With a row here, the file
    -- must be written anew.
    CREATE TABLE rewrite_due (id INTEGER PRIMARY KEY CHECK (id = 1));
    INSERT INTO rewrite_due SELECT 1 WHERE EXISTS (SELECT 1 FROM notes);";

/// What each version from 2 on needs to become the next one.
const UPGRADES: [(i64, &str); 4] = [
    (2, UPGRADE_TO_V3),
    (3, UPGRADE_TO_V4),
    (4, UPGRADE_TO_V5),
    (5, UPGRADE_TO_V6),
];

/// Points where the tests interrupt a migration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Start,
    BackupWritten,
    BackupReady,
    BeforeCommit,
}

type Reached<'a> = &'a dyn Fn(Stage, &Connection);

pub(crate) struct Store {
    conn: Connection,
    media: Media,
    recovery: Recovery,
}

impl Store {
    pub(crate) fn open(profile_dir: &Path) -> Result<Self, CoreError> {
        Self::open_with(profile_dir, &|_, _| {})
    }

    fn open_with(profile_dir: &Path, reached: Reached) -> Result<Self, CoreError> {
        fs::create_dir_all(profile_dir).map_err(|_| CoreError::new(ErrorCode::StoreUnavailable))?;
        let conn = Connection::open(profile_dir.join(DATABASE_FILE)).map_err(open_error)?;
        // One root core per profile: the first exclusive transaction keeps the file lock until close.
        conn.pragma_update(None, "locking_mode", "EXCLUSIVE")
            .map_err(open_error)?;
        conn.pragma_update(None, "foreign_keys", true)
            .map_err(open_error)?;
        // Overwrites what is deleted, so that the words of a deleted note do not stay in the file.
        conn.pragma_update_and_check(None, "secure_delete", true, |_| Ok(()))
            .map_err(open_error)?;
        // Writing the store anew needs a second copy for a moment. It never goes to another folder.
        conn.pragma_update(None, "temp_store", "MEMORY")
            .map_err(open_error)?;
        // A held profile is reported at once rather than after rusqlite's 5 s busy wait.
        conn.busy_timeout(std::time::Duration::ZERO)
            .map_err(open_error)?;
        let mut store = Self {
            conn,
            media: Media::new(profile_dir),
            recovery: Recovery::default(),
        };
        match store.version()? {
            0 => store.create()?,
            1 => store.migrate_v1(profile_dir, reached)?,
            old @ 2..SCHEMA_VERSION => store.upgrade(old, profile_dir, reached)?,
            SCHEMA_VERSION => {}
            _ => return Err(CoreError::new(ErrorCode::StoreIncompatible)),
        }
        store.recover().map_err(|fault| {
            CoreError::new(match fault {
                Fault::Write => ErrorCode::StoreNotWritable,
                _ => ErrorCode::StoreUnavailable,
            })
        })?;
        Ok(store)
    }

    fn exclusive(&mut self) -> rusqlite::Result<Transaction<'_>> {
        self.conn
            .transaction_with_behavior(TransactionBehavior::Exclusive)
    }

    /// Also takes the lock, so nobody else writes between the backup and the migration.
    fn version(&mut self) -> Result<i64, CoreError> {
        let tx = self.exclusive().map_err(open_error)?;
        let version = tx
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(open_error)?;
        tx.commit().map_err(open_error)?;
        Ok(version)
    }

    fn create(&mut self) -> Result<(), CoreError> {
        let create = |tx: Transaction<'_>| {
            tx.execute_batch(CREATE_V2)?;
            tx.execute(
                "INSERT INTO preferences VALUES (1, NULL, ?1, 0)",
                [Shortcut::DEFAULT.to_string()],
            )?;
            for (_, upgrade) in UPGRADES {
                tx.execute_batch(upgrade)?;
            }
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            tx.commit()
        };
        self.exclusive().and_then(create).map_err(open_error)
    }

    /// Any failure leaves the version 1 store as it was, or a whole store of a later version.
    fn migrate_v1(&mut self, dir: &Path, reached: Reached) -> Result<(), CoreError> {
        let failed = || CoreError::new(ErrorCode::StoreMigrationFailed);
        reached(Stage::Start, &self.conn);
        self.back_up(dir, reached).ok_or_else(failed)?;
        reached(Stage::BackupReady, &self.conn);
        let migrate = |tx: Transaction<'_>| {
            tx.execute_batch("ALTER TABLE preferences RENAME TO preferences_v1;")?;
            tx.execute_batch(CREATE_V2)?;
            // The revision goes on from where it was, so it never repeats.
            let copied = tx.execute(
                "INSERT INTO preferences SELECT id, NULL, ?1, revision FROM preferences_v1",
                [Shortcut::DEFAULT.to_string()],
            )?;
            if copied != 1 {
                return Err(rusqlite::Error::StatementChangedRows(copied));
            }
            tx.execute_batch("DROP TABLE preferences_v1;")?;
            tx.pragma_update(None, "user_version", 2)?;
            reached(Stage::BeforeCommit, &tx);
            tx.commit()
        };
        self.exclusive().and_then(migrate).map_err(|_| failed())?;
        self.upgrade(2, dir, reached)
    }

    /// Goes one version at a time, each after a backup of its own. Any failure leaves the store
    /// whole at the version it had reached.
    fn upgrade(&mut self, from: i64, dir: &Path, reached: Reached) -> Result<(), CoreError> {
        let failed = || CoreError::new(ErrorCode::StoreMigrationFailed);
        for (version, upgrade) in UPGRADES {
            if version < from {
                continue;
            }
            reached(Stage::Start, &self.conn);
            self.back_up(dir, reached).ok_or_else(failed)?;
            reached(Stage::BackupReady, &self.conn);
            let migrate = |tx: Transaction<'_>| {
                tx.execute_batch(upgrade)?;
                tx.pragma_update(None, "user_version", version + 1)?;
                reached(Stage::BeforeCommit, &tx);
                tx.commit()
            };
            self.exclusive().and_then(migrate).map_err(|_| failed())?;
        }
        Ok(())
    }

    /// Writes and checks a copy, and only then gives it its final name, which contains the
    /// version. Never replaces a file.
    fn back_up(&self, dir: &Path, reached: Reached) -> Option<()> {
        let version: i64 = self
            .conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .ok()?;
        let backup = format!("{DATABASE_FILE}.v{version}-backup");
        let partial = dir.join(format!("{backup}.partial"));
        match fs::remove_file(&partial) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return None,
            _ => {}
        }
        self.conn
            .execute("VACUUM INTO ?1", [partial.to_str()?])
            .ok()?;
        reached(Stage::BackupWritten, &self.conn);
        let copy = Connection::open_with_flags(&partial, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
        let copied: i64 = copy
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .ok()?;
        let check: String = copy
            .pragma_query_value(None, "integrity_check", |row| row.get(0))
            .ok()?;
        copy.close().ok()?;
        if copied != version || check != "ok" {
            return None;
        }
        OpenOptions::new()
            .write(true)
            .open(&partial)
            .and_then(|file| file.sync_all())
            .ok()?;
        let content = fs::read(&partial).ok()?;
        for number in 1.. {
            let name = match number {
                1 => dir.join(&backup),
                n => dir.join(format!("{backup}-{n}")),
            };
            // The profile lock keeps other copies of the app from taking the name meanwhile.
            match fs::symlink_metadata(&name) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    fs::rename(&partial, name).ok()?;
                    break;
                }
                Err(_) => return None,
                // An interrupted migration left the same backup. Repeating it adds no second one.
                Ok(file) if file.is_file() && fs::read(&name).is_ok_and(|old| old == content) => {
                    fs::remove_file(&partial).ok()?;
                    break;
                }
                Ok(_) => {}
            }
        }
        sync_dir(dir).ok()
    }

    pub(crate) fn preferences(&self) -> Result<Preferences, CoreError> {
        read_preferences(&self.conn).map_err(|_| CoreError::new(ErrorCode::StoreUnavailable))
    }

    pub(crate) fn set_hide_shortcut(
        &mut self,
        shortcut: Option<Shortcut>,
    ) -> Result<(Preferences, bool), CoreError> {
        self.update(
            |old| old.hide_shortcut != shortcut,
            |tx| {
                tx.execute(
                    "UPDATE preferences SET hide_shortcut = ?1, revision = revision + 1
                     WHERE id = 1",
                    [shortcut.map(|shortcut| shortcut.to_string())],
                )
            },
        )
    }

    pub(crate) fn set_captions(
        &mut self,
        captions: CaptionStyle,
    ) -> Result<(Preferences, bool), CoreError> {
        self.update(
            |old| old.captions != captions,
            |tx| {
                tx.execute(
                    "UPDATE preferences SET caption_size = ?1, caption_opacity = ?2,
                     show_vietnamese = ?3, revision = revision + 1 WHERE id = 1",
                    params![captions.size, captions.opacity, captions.vietnamese],
                )
            },
        )
    }

    pub(crate) fn save_placement(
        &mut self,
        placement: &PanelPlacement,
    ) -> Result<(Preferences, bool), CoreError> {
        self.update(
            |old| old.placement != *placement,
            |tx| {
                for (display, bounds) in &placement.displays {
                    tx.execute(
                        "INSERT INTO panel_bounds VALUES (?1, ?2, ?3, ?4, ?5)
                         ON CONFLICT (display) DO UPDATE
                         SET left = ?2, top = ?3, width = ?4, height = ?5",
                        params![
                            display,
                            bounds.left,
                            bounds.top,
                            bounds.width,
                            bounds.height
                        ],
                    )?;
                }
                tx.execute(
                    "UPDATE preferences SET preferred_display = ?1, revision = revision + 1
                     WHERE id = 1",
                    [&placement.preferred_display],
                )
            },
        )
    }

    /// Returns the committed state and whether this call changed it.
    fn update(
        &mut self,
        differs: impl FnOnce(&Preferences) -> bool,
        write: impl FnOnce(&Transaction<'_>) -> rusqlite::Result<usize>,
    ) -> Result<(Preferences, bool), CoreError> {
        let failed = |_: rusqlite::Error| CoreError::new(ErrorCode::StoreWriteFailed);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(failed)?;
        let old = read_preferences(&tx).map_err(failed)?;
        if !differs(&old) {
            return Ok((old, false));
        }
        write(&tx).map_err(failed)?;
        let new = read_preferences(&tx).map_err(failed)?;
        tx.commit().map_err(failed)?;
        Ok((new, true))
    }
}

fn read_preferences(conn: &Connection) -> rusqlite::Result<Preferences> {
    let (preferred_display, shortcut, keep_audio, revision, captions): (
        _,
        Option<String>,
        _,
        i64,
        _,
    ) = conn.query_row(
        "SELECT preferred_display, hide_shortcut, keep_audio, revision,
             caption_size, caption_opacity, show_vietnamese
         FROM preferences WHERE id = 1",
        [],
        |row| {
            let captions = CaptionStyle {
                size: row.get(4)?,
                opacity: row.get(5)?,
                vietnamese: row.get(6)?,
            };
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, captions))
        },
    )?;
    let displays = conn
        .prepare_cached("SELECT display, left, top, width, height FROM panel_bounds")?
        .query_map([], |row| {
            let bounds = RelativeBounds {
                left: row.get(1)?,
                top: row.get(2)?,
                width: row.get(3)?,
                height: row.get(4)?,
            };
            Ok((row.get(0)?, bounds))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Preferences {
        placement: PanelPlacement {
            preferred_display,
            displays,
        },
        hide_shortcut: shortcut
            .map(|text| text.parse())
            .transpose()
            .map_err(|()| rusqlite::Error::InvalidQuery)?,
        keep_audio,
        captions,
        revision: u64::try_from(revision)
            .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(3, revision))?,
    })
}

fn open_error(error: rusqlite::Error) -> CoreError {
    let code = match error.sqlite_error_code() {
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked) => {
            ErrorCode::StoreInUse
        }
        _ => ErrorCode::StoreUnavailable,
    };
    CoreError::new(code)
}

/// A place where the tests end the process or let the work fail. Nothing happens in the app.
#[cfg(not(test))]
fn step(_: &Connection) -> std::io::Result<()> {
    Ok(())
}
#[cfg(test)]
use sessions_tests::step;

#[cfg(test)]
mod sessions_tests;
#[cfg(test)]
mod tests;
