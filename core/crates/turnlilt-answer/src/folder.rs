use std::fs::{self, DirBuilder};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{self, ErrorKind};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

const NAME: &str = "turnlilt-answer-";
// Forced by Claude Code: it shortens a longer name and adds a code to it.
const LONGEST_NAME: usize = 200;

pub(crate) struct Folder {
    path: PathBuf,
    kept: PathBuf,
}

impl Folder {
    pub(crate) fn create(parent: &Path, home: &Path) -> io::Result<Self> {
        fs::create_dir_all(parent)?;
        let random = RandomState::new().build_hasher().finish();
        let path = parent.canonicalize()?.join(format!("{NAME}{random:016x}"));
        let kept = kept_by_claude(home, &path).ok_or(ErrorKind::InvalidFilename)?;
        DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Self { path, kept })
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

pub(crate) fn delete_left_behind(parent: &Path, home: &Path) {
    let Ok(parent) = parent.canonicalize() else {
        return;
    };
    let Ok(entries) = fs::read_dir(&parent) else {
        return;
    };
    for entry in entries.flatten() {
        let is_ours = entry.file_name().to_string_lossy().starts_with(NAME)
            && entry.file_type().is_ok_and(|it| it.is_dir());
        let path = entry.path();
        if is_ours && let Some(kept) = kept_by_claude(home, &path) {
            drop(Folder { path, kept });
        }
    }
}
