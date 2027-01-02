use std::fs::{self, DirBuilder, File, TryLockError};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{self, ErrorKind};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use turnlilt_helper::Limit;

const OF_A_WORKER: &str = "turnlilt-answer-";
const OF_A_REQUEST: &str = "copy-";
const LOCK_OF_ALL: &str = "turnlilt-answers.lock";
const LOCK: &str = "lock";
const LOOK_FOR_LOCK: Duration = Duration::from_millis(20);
// Forced by Claude Code: it shortens a longer name and adds a code to it.
const LONGEST_NAME: usize = 200;

pub(crate) struct Own {
    path: PathBuf,
    _lock: File,
}

impl Own {
    pub(crate) fn create(parent: &Path, limit: &Limit) -> io::Result<Self> {
        fs::create_dir_all(parent)?;
        let parent = parent.canonicalize()?;
        let _alone = loop {
            if let Some(lock) = lock(&parent.join(LOCK_OF_ALL))? {
                break lock;
            }
            if limit.left().is_zero() {
                return Err(ErrorKind::TimedOut.into());
            }
            thread::sleep(LOOK_FOR_LOCK);
        };
        let path = create_private(&parent, OF_A_WORKER)?;
        let lock = lock(&path.join(LOCK))?.ok_or(ErrorKind::ResourceBusy)?;
        Ok(Self { path, _lock: lock })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub(crate) struct Folder {
    path: PathBuf,
    kept: PathBuf,
}

impl Folder {
    pub(crate) fn create(parent: &Path, home: &Path) -> io::Result<Self> {
        let path = create_private(&parent.canonicalize()?, OF_A_REQUEST)?;
        match kept_by_claude(home, &path) {
            Some(kept) => Ok(Self { path, kept }),
            None => {
                fs::remove_dir(&path)?;
                Err(ErrorKind::InvalidFilename.into())
            }
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn kept(&self) -> &Path {
        &self.kept
    }

    pub(crate) fn forget_session(&self) {
        let _ = fs::remove_dir_all(&self.kept);
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        self.forget_session();
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn create_private(parent: &Path, name: &str) -> io::Result<PathBuf> {
    let random = RandomState::new().build_hasher().finish();
    let path = parent.join(format!("{name}{random:016x}"));
    DirBuilder::new().mode(0o700).create(&path)?;
    Ok(path)
}

fn lock(path: &Path) -> io::Result<Option<File>> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

fn kept_by_claude(home: &Path, folder: &Path) -> Option<PathBuf> {
    let name: String = folder
        .to_str()?
        .encode_utf16()
        .map(|unit| match u8::try_from(unit) {
            Ok(byte) if byte.is_ascii_alphanumeric() => char::from(byte),
            _ => '-',
        })
        .collect();
    (name.len() <= LONGEST_NAME).then(|| home.join(".claude/projects").join(name))
}

fn folders_in(parent: &Path, name: &str) -> Vec<PathBuf> {
    let entries = fs::read_dir(parent).into_iter().flatten().flatten();
    let is_named = |it: &fs::DirEntry| {
        it.file_name().to_string_lossy().starts_with(name)
            && it.file_type().is_ok_and(|it| it.is_dir())
    };
    entries.filter(is_named).map(|it| it.path()).collect()
}

pub(crate) fn delete_left_behind(parent: &Path, home: &Path) {
    let Ok(parent) = parent.canonicalize() else {
        return;
    };
    let Ok(Some(_alone)) = lock(&parent.join(LOCK_OF_ALL)) else {
        return;
    };
    for path in folders_in(&parent, OF_A_WORKER) {
        let Ok(Some(lock)) = lock(&path.join(LOCK)) else {
            continue;
        };
        for path in folders_in(&path, OF_A_REQUEST) {
            if let Some(kept) = kept_by_claude(home, &path) {
                drop(Folder { path, kept });
            }
        }
        drop(Own { path, _lock: lock });
    }
}
