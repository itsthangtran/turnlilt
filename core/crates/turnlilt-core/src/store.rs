use std::path::Path;

use rusqlite::{Connection, TransactionBehavior};

use crate::{CoreError, ErrorCode, Preferences};

pub const DATABASE_FILE: &str = "turnlilt.sqlite3";
const SCHEMA_VERSION: i64 = 1;

pub(crate) struct Store {
    conn: Connection,
}

impl Store {
    pub(crate) fn open(profile_dir: &Path) -> Result<Self, CoreError> {
        std::fs::create_dir_all(profile_dir)
            .map_err(|_| CoreError::new(ErrorCode::StoreUnavailable))?;
        let conn = Connection::open(profile_dir.join(DATABASE_FILE)).map_err(open_error)?;
        // One root core per profile: the first exclusive transaction keeps the file lock until close.
        conn.pragma_update(None, "locking_mode", "EXCLUSIVE")
            .map_err(open_error)?;
        // A held profile is reported at once rather than after rusqlite's 5 s busy wait.
        conn.busy_timeout(std::time::Duration::ZERO)
            .map_err(open_error)?;
        let mut store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&mut self) -> Result<(), CoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Exclusive)
            .map_err(open_error)?;
        let version: i64 = tx
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(open_error)?;
        match version {
            0 => tx
                .execute_batch(
                    "CREATE TABLE preferences (
                        id INTEGER PRIMARY KEY CHECK (id = 1),
                        keep_suggestions_floating INTEGER NOT NULL,
                        revision INTEGER NOT NULL
                    );
                    INSERT INTO preferences VALUES (1, 0, 0);
                    PRAGMA user_version = 1;",
                )
                .map_err(open_error)?,
            SCHEMA_VERSION => {}
            _ => return Err(CoreError::new(ErrorCode::StoreIncompatible)),
        }
        tx.commit().map_err(open_error)
    }

    pub(crate) fn preferences(&self) -> Result<Preferences, CoreError> {
        Self::read_preferences(&self.conn)
    }

    fn read_preferences(conn: &Connection) -> Result<Preferences, CoreError> {
        conn.query_row(
            "SELECT keep_suggestions_floating, revision FROM preferences WHERE id = 1",
            [],
            |row| {
                let revision: i64 = row.get(1)?;
                Ok(Preferences {
                    keep_suggestions_floating: row.get(0)?,
                    revision: u64::try_from(revision)
                        .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(1, revision))?,
                })
            },
        )
        .map_err(|_| CoreError::new(ErrorCode::StoreUnavailable))
    }

    /// Returns the committed state and whether this call changed it.
    pub(crate) fn set_keep_suggestions_floating(
        &mut self,
        value: bool,
    ) -> Result<(Preferences, bool), CoreError> {
        let failed = |_: rusqlite::Error| CoreError::new(ErrorCode::StoreWriteFailed);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(failed)?;
        let changed = tx
            .execute(
                "UPDATE preferences
                 SET keep_suggestions_floating = ?1, revision = revision + 1
                 WHERE id = 1 AND keep_suggestions_floating != ?1",
                [value],
            )
            .map_err(failed)?
            == 1;
        let state = Self::read_preferences(&tx)?;
        if state.keep_suggestions_floating != value {
            return Err(CoreError::new(ErrorCode::StoreWriteFailed));
        }
        tx.commit().map_err(failed)?;
        Ok((state, changed))
    }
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
