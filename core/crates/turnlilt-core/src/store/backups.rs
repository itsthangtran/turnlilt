//! Removes the copies that earlier updates left, once a note is deleted, because they still have its
//! words. Without a deletion they stay.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Read};
use std::path::Path;

use rusqlite::Transaction;

use super::sessions::Fault;
use super::{DATABASE_FILE, SCHEMA_VERSION, Store, step};
use crate::media::sync_dir;

/// What SQLite can leave beside a store.
const SIDES: [&str; 3] = ["-journal", "-wal", "-shm"];

/// Asks for the removal of every backup of a version before this one. One that a later update writes
/// does not have the deleted note and stays.
pub(super) fn condemn(tx: &Transaction<'_>) -> Result<(), Fault> {
    tx.execute(
        "INSERT INTO removed_backups VALUES (?1) ON CONFLICT DO NOTHING",
        [SCHEMA_VERSION],
    )?;
    Ok(())
}

impl Store {
    /// Does what [`condemn`] asked for. After an error the next call goes on.
    pub(super) fn remove_backups(&mut self) -> Result<(), Fault> {
        let before: Option<i64> = self
            .conn
            .prepare_cached("SELECT max(before) FROM removed_backups")?
            .query_row([], |row| row.get(0))?;
        let Some(before) = before else {
            return Ok(());
        };
        self.attempt(|tx, media| {
            remove(media.profile_dir(), before, || step(tx))?;
            tx.execute("DELETE FROM removed_backups", [])?;
            Ok(())
        })
    }
}

fn remove(dir: &Path, before: i64, step: impl Fn() -> io::Result<()>) -> io::Result<()> {
    let mut names = Vec::new();
    for file in fs::read_dir(dir)? {
        // The store writes no name that is not text.
        names.extend(file?.file_name().into_string().ok());
    }
    // What belongs to a backup goes before it, because only the backup shows whose it is.
    names.sort_unstable_by(|a, b| b.cmp(a));
    let mut result = Ok(());
    for name in names {
        let backup = SIDES.iter().find_map(|side| name.strip_suffix(side));
        let backup = backup.unwrap_or(&name);
        let Some(version) = version(backup).filter(|version| *version < before) else {
            continue;
        };
        step()?;
        let removed = is_ours(&dir.join(backup), version).and_then(|is_ours| {
            let path = dir.join(&name);
            // Never follows a link. The store makes none, and no folder either.
            if is_ours && fs::symlink_metadata(&path)?.is_file() {
                fs::remove_file(path)?;
            }
            Ok(())
        });
        // The others go all the same.
        result = result.and(removed);
    }
    result.and(sync_dir(dir))
}

/// The version in a name that [`Store::back_up`] gives, also before the copy was checked.
fn version(name: &str) -> Option<i64> {
    let (version, rest) = name
        .strip_prefix(DATABASE_FILE)?
        .strip_prefix(".v")?
        .split_once("-backup")?;
    let number = |text: &str| {
        let number = text.parse::<i64>().ok()?;
        (number > 0 && number.to_string() == text).then_some(number)
    };
    let is_name = matches!(rest, "" | ".partial")
        || (rest.strip_prefix('-').and_then(number)).is_some_and(|copy| copy > 1);
    number(version).filter(|_| is_name)
}

/// Whether the file is a store of this version, and not something else that had the name first. An
/// unfinished copy has no name that anything else could have kept, because each update removes it.
fn is_ours(path: &Path, version: i64) -> io::Result<bool> {
    if path.extension().is_some_and(|end| end == "partial") {
        return Ok(true);
    }
    match fs::symlink_metadata(path) {
        Ok(found) if !found.is_file() => return Ok(false),
        // Only its side files are left.
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(true),
        found => found?,
    };
    let mut header = [0; 64];
    match File::open(path)?.read_exact(&mut header) {
        Err(error) if error.kind() == ErrorKind::UnexpectedEof => return Ok(false),
        read => read?,
    }
    let stored = i32::from_be_bytes([header[60], header[61], header[62], header[63]]);
    Ok(header.starts_with(b"SQLite format 3\0") && i64::from(stored) == version)
}
