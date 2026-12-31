use std::fs::{self, File};
use std::io::{self, ErrorKind, Read};
use std::path::Path;

use rusqlite::Transaction;

use super::sessions::Fault;
use super::{DATABASE_FILE, SCHEMA_VERSION, Store, fault_point};
use crate::media::sync_dir;

const SQLITE_SIDE_FILES: [&str; 3] = ["-journal", "-wal", "-shm"];

pub(super) fn condemn_older_backups(tx: &Transaction<'_>) -> Result<(), Fault> {
    tx.execute(
        "INSERT INTO removed_backups VALUES (?1) ON CONFLICT DO NOTHING",
        [SCHEMA_VERSION],
    )?;
    Ok(())
}

impl Store {
    pub(super) fn remove_condemned_backups(&mut self) -> Result<(), Fault> {
        let before: Option<i64> = self
            .conn
            .prepare_cached("SELECT max(before) FROM removed_backups")?
            .query_row([], |row| row.get(0))?;
        let Some(before) = before else {
            return Ok(());
        };
        self.attempt(|tx, media| {
            remove(media.profile_dir(), before, || fault_point(tx))?;
            tx.execute("DELETE FROM removed_backups", [])?;
            Ok(())
        })
    }
}

fn remove(dir: &Path, before: i64, step: impl Fn() -> io::Result<()>) -> io::Result<()> {
    let mut names = Vec::new();
    for file in fs::read_dir(dir)? {
        names.extend(file?.file_name().into_string().ok());
    }
    let side_files_before_their_backup = |a: &String, b: &String| b.cmp(a);
    names.sort_unstable_by(side_files_before_their_backup);
    let mut result = Ok(());
    for name in names {
        let backup = SQLITE_SIDE_FILES
            .iter()
            .find_map(|side| name.strip_suffix(side));
        let backup = backup.unwrap_or(&name);
        let Some(version) = version_in_name(backup).filter(|version| *version < before) else {
            continue;
        };
        step()?;
        let removed = is_ours(&dir.join(backup), version).and_then(|is_ours| {
            let path = dir.join(&name);
            if is_ours && fs::symlink_metadata(&path)?.is_file() {
                fs::remove_file(path)?;
            }
            Ok(())
        });
        result = result.and(removed);
    }
    result.and(sync_dir(dir))
}

fn version_in_name(name: &str) -> Option<i64> {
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

fn is_ours(path: &Path, version: i64) -> io::Result<bool> {
    let is_unfinished_copy = path.extension().is_some_and(|end| end == "partial");
    if is_unfinished_copy {
        return Ok(true);
    }
    match fs::symlink_metadata(path) {
        Ok(found) if !found.is_file() => return Ok(false),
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
