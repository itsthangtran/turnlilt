use std::fs::{self, OpenOptions};
use std::path::Path;

use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior, params};

use crate::{CoreError, ErrorCode, PanelPlacement, Preferences, RelativeBounds, Shortcut};

pub const DATABASE_FILE: &str = "turnlilt.sqlite3";
/// The store as it was before the version 2 migration. Kept for recovery, never read by the app.
/// When the name is taken by something else, a number follows it: `.v1-backup-2`.
pub const V1_BACKUP_FILE: &str = "turnlilt.sqlite3.v1-backup";
const PARTIAL_BACKUP_FILE: &str = "turnlilt.sqlite3.v1-backup.partial";
const SCHEMA_VERSION: i64 = 2;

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
        // A held profile is reported at once rather than after rusqlite's 5 s busy wait.
        conn.busy_timeout(std::time::Duration::ZERO)
            .map_err(open_error)?;
        let mut store = Self { conn };
        match store.version()? {
            0 => store.create()?,
            1 => store.migrate_v1(profile_dir, reached)?,
            SCHEMA_VERSION => {}
            _ => return Err(CoreError::new(ErrorCode::StoreIncompatible)),
        }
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
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            tx.commit()
        };
        self.exclusive().and_then(create).map_err(open_error)
    }

    /// Any failure leaves the version 1 store as it was.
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
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            reached(Stage::BeforeCommit, &tx);
            tx.commit()
        };
        self.exclusive().and_then(migrate).map_err(|_| failed())
    }

    /// Writes and checks a copy, and only then gives it its final name. Never replaces a file.
    fn back_up(&self, dir: &Path, reached: Reached) -> Option<()> {
        let partial = dir.join(PARTIAL_BACKUP_FILE);
        match fs::remove_file(&partial) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return None,
            _ => {}
        }
        self.conn
            .execute("VACUUM INTO ?1", [partial.to_str()?])
            .ok()?;
        reached(Stage::BackupWritten, &self.conn);
        let copy = Connection::open_with_flags(&partial, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
        let version: i64 = copy
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .ok()?;
        let check: String = copy
            .pragma_query_value(None, "integrity_check", |row| row.get(0))
            .ok()?;
        copy.close().ok()?;
        if version != 1 || check != "ok" {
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
                1 => dir.join(V1_BACKUP_FILE),
                n => dir.join(format!("{V1_BACKUP_FILE}-{n}")),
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
        // Makes the new name durable. Windows cannot open a directory as a file.
        #[cfg(unix)]
        fs::File::open(dir).and_then(|dir| dir.sync_all()).ok()?;
        Some(())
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
    let (preferred_display, shortcut, revision): (_, Option<String>, i64) = conn.query_row(
        "SELECT preferred_display, hide_shortcut, revision FROM preferences WHERE id = 1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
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
        revision: u64::try_from(revision)
            .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(2, revision))?,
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

#[cfg(test)]
mod tests;
