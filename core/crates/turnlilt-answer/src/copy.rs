use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path};
use std::process::Command;

use turnlilt_core::answers::AnswerProblem;
use turnlilt_helper::Limit;

use crate::Surroundings;
use crate::folder::Folder;
use crate::keys::{holds_a_key, names_a_key};
use crate::process::{Broken, run, with_only};

const KINDS: [&str; 12] = [
    "ts", "tsx", "js", "jsx", "mjs", "sql", "md", "mdx", "graphql", "prisma", "kt", "swift",
];
const KIND_BY_NAME: &str = "package.json";
const LARGEST_FILE: u64 = 1_000_000;

struct Room {
    files: usize,
    bytes: usize,
}

impl Room {
    const OF_A_COPY: Self = Self {
        files: 50_000,
        bytes: 200_000_000,
    };

    fn take(&mut self, bytes: usize) -> Option<()> {
        self.files = self.files.checked_sub(1)?;
        self.bytes = self.bytes.checked_sub(bytes)?;
        Some(())
    }
}

pub(crate) fn copy(
    project: &Path,
    parent: &Path,
    surroundings: &Surroundings,
    limit: &Limit,
) -> Result<Folder, AnswerProblem> {
    let files = tracked(project, surroundings, limit)?;
    let broken = |_: io::Error| AnswerProblem::NotWorking;
    let folder = Folder::create(parent, &surroundings.home).map_err(broken)?;
    let mut real_folders = HashMap::new();
    let mut room = Room::OF_A_COPY;
    for name in files.split(|byte| *byte == 0) {
        if limit.left().is_zero() {
            return Err(AnswerProblem::TookTooLong);
        }
        let name = Path::new(OsStr::from_bytes(name));
        if !may_be_read(name) || !is_real_file(project, name, &mut real_folders) {
            continue;
        }
        let Some(bytes) = read(&project.join(name)) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        if text.contains('\0') || holds_a_key(&text) {
            continue;
        }
        room.take(text.len())
            .ok_or(AnswerProblem::ProjectUnreadable)?;
        let target = folder.path().join(name);
        fs::create_dir_all(target.parent().unwrap_or(folder.path())).map_err(broken)?;
        fs::write(&target, text.as_bytes()).map_err(broken)?;
    }
    if room.files == Room::OF_A_COPY.files {
        return Err(AnswerProblem::ProjectUnreadable);
    }
    Ok(folder)
}

fn read(file: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut file = File::open(file).ok()?.take(LARGEST_FILE + 1);
    let length = file.read_to_end(&mut bytes).ok()?;
    (length as u64 <= LARGEST_FILE).then_some(bytes)
}

fn tracked(
    project: &Path,
    surroundings: &Surroundings,
    limit: &Limit,
) -> Result<Vec<u8>, AnswerProblem> {
    let mut git = Command::new("git");
    with_only(&mut git, surroundings)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        // Forced by Git: the settings of a project can name programs that it starts, and a download
        // of missing parts starts others.
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", "")
        .args(["--no-pager", "-c", "core.fsmonitor=false"])
        .args(["-c", "core.hooksPath=/dev/null", "-C"])
        .arg(project)
        .args(["ls-files", "-z"]);
    match run(&mut git, String::new(), limit, || true) {
        Ok(output) if output.succeeded => Ok(output.bytes),
        Ok(_) | Err(Broken::Failed) => Err(AnswerProblem::ProjectUnreadable),
        Err(Broken::OutOfTime) => Err(AnswerProblem::TookTooLong),
    }
}

fn may_be_read(name: &Path) -> bool {
    let is_listed = name.file_name() == Some(OsStr::new(KIND_BY_NAME))
        || name
            .extension()
            .and_then(OsStr::to_str)
            .is_some_and(|it| KINDS.contains(&it));
    is_listed
        && name.components().all(|part| match part {
            Component::Normal(part) => !names_a_key(&part.to_string_lossy()),
            _ => false,
        })
}

fn is_real_file<'a>(
    project: &Path,
    name: &'a Path,
    real_folders: &mut HashMap<&'a Path, bool>,
) -> bool {
    let mut above = name
        .ancestors()
        .skip(1)
        .filter(|it| !it.as_os_str().is_empty());
    let is_inside = above.all(|it| {
        *real_folders
            .entry(it)
            .or_insert_with(|| fs::symlink_metadata(project.join(it)).is_ok_and(|it| it.is_dir()))
    });
    is_inside && fs::symlink_metadata(project.join(name)).is_ok_and(|it| it.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_has_room_for_so_many_files_and_bytes() {
        let mut room = Room {
            files: 2,
            bytes: 10,
        };
        assert!(room.take(4).is_some() && room.take(6).is_some());
        assert!(room.take(0).is_none(), "a third file");
        let mut room = Room {
            files: 2,
            bytes: 10,
        };
        assert!(room.take(11).is_none());
    }

    #[test]
    fn only_listed_kinds_below_the_project_without_a_name_of_keys_are_read() {
        for name in ["src/a.ts", "package.json", "web/package.json", "token.ts"] {
            assert!(may_be_read(Path::new(name)), "{name}");
        }
        for name in [
            "",
            "a.json",
            "id_rsa",
            "key.pem",
            ".env.ts",
            "secrets.prod.ts",
            "config/secrets/prod.md",
            "api-keys.js",
            "../a.ts",
            "/a.ts",
        ] {
            assert!(!may_be_read(Path::new(name)), "{name}");
        }
    }
}
