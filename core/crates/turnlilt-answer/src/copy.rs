use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path};
use std::process::Command;
use std::{fs, io};

use turnlilt_core::answers::AnswerProblem;
use turnlilt_helper::Limit;

use crate::Surroundings;
use crate::folder::Folder;
use crate::process::{Broken, run, with_only};

const KINDS: [&str; 12] = [
    "ts", "tsx", "js", "jsx", "mjs", "sql", "md", "mdx", "graphql", "prisma", "kt", "swift",
];
const KIND_BY_NAME: &str = "package.json";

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
    let mut is_empty = true;
    for name in files.split(|byte| *byte == 0) {
        if limit.left().is_zero() {
            return Err(AnswerProblem::TookTooLong);
        }
        let name = Path::new(OsStr::from_bytes(name));
        if !may_be_read(name) || !is_real_file(project, name, &mut real_folders) {
            continue;
        }
        let Ok(bytes) = fs::read(project.join(name)) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        if text.contains('\0') || holds_a_key(&text) {
            continue;
        }
        let target = folder.path().join(name);
        fs::create_dir_all(target.parent().unwrap_or(folder.path())).map_err(broken)?;
        fs::write(&target, text.as_bytes()).map_err(broken)?;
        is_empty = false;
    }
    if is_empty {
        return Err(AnswerProblem::ProjectUnreadable);
    }
    Ok(folder)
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
            Component::Normal(part) => !is_named_like_a_key(&part.to_string_lossy()),
            _ => false,
        })
}

fn is_named_like_a_key(name: &str) -> bool {
    const HIDDEN: [&str; 3] = [".env", ".ssh", ".aws"];
    const NAMES: [&str; 12] = [
        "secret",
        "secrets",
        "credentials",
        "passwords",
        "apikey",
        "apikeys",
        "privatekey",
        "privatekeys",
        "idrsa",
        "iddsa",
        "idecdsa",
        "ided25519",
    ];
    let name = name.to_lowercase();
    let first = name.trim_start_matches('.').split('.').next();
    let plain = first.unwrap_or_default().replace(['-', '_'], "");
    HIDDEN.iter().any(|it| name.starts_with(it)) || NAMES.contains(&plain.as_str())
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

fn many(text: &str, is_part: impl Fn(char) -> bool) -> usize {
    text.find(|it| !is_part(it)).unwrap_or(text.len())
}

fn holds_a_key(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    let after = |start: &'static str| {
        let places = text.match_indices(start);
        places.map(|(at, found)| &text[at + found.len()..])
    };
    let plain = |it: char| it.is_ascii_alphanumeric();
    let wide = |it: char| it.is_ascii_alphanumeric() || matches!(it, '_' | '-');
    let is_private = |rest: &str| {
        let words = many(rest, |it| it.is_ascii_lowercase() || it == ' ');
        rest[..words].contains("private")
    };
    let is_token = |rest: &str| {
        let first = many(rest, wide);
        let second = rest[first..].strip_prefix('.');
        first >= 20 && second.is_some_and(|it| many(it, wide) >= 20)
    };
    after("-----begin ").any(is_private)
        || after("akia").any(|it| many(it, plain) >= 16)
        || after("aiza").any(|it| many(it, wide) >= 35)
        || after("eyj").any(is_token)
        || ["ghp_", "gho_", "ghu_", "ghs_", "ghr_"]
            .into_iter()
            .any(|it| after(it).any(|it| many(it, plain) >= 30))
        || ["password", "secret", "token", "apikey", "api_key"]
            .into_iter()
            .any(|it| after(it).any(is_given_a_value))
}

fn is_given_a_value(after_name: &str) -> bool {
    let quotes = ['"', '\''];
    let rest = after_name.strip_prefix(quotes).unwrap_or(after_name);
    let value = rest
        .trim_start()
        .strip_prefix([':', '='])
        .and_then(|it| it.trim_start().strip_prefix(quotes));
    value.is_some_and(|value| {
        let length = many(value, |it| !it.is_whitespace() && !"\"'${}".contains(it));
        value[..length].chars().count() >= 12 && value[length..].starts_with(quotes)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_looks_like_a_key_is_noticed() {
        let long = "a1".repeat(20);
        for text in [
            "-----BEGIN RSA PRIVATE KEY-----".to_owned(),
            format!("const id = 'AKIA{}'", &long[..16]),
            format!("AIza{}", &long[..35]),
            format!("eyJ{long}.{long}"),
            format!("ghp_{}", &long[..30]),
            format!("\"apiKey\": \"{long}\""),
            format!("let DB_PASSWORD='{long}'"),
            format!("token =\n  \"{long}\""),
        ] {
            assert!(holds_a_key(&text), "{text}");
        }
    }

    #[test]
    fn ordinary_code_about_keys_is_kept() {
        for text in [
            "const token = await nextToken(stream, options);",
            "password: 'too short'",
            "secret: \"${process.env.THE_SECRET_OF_IT}\"",
            "-----BEGIN CERTIFICATE-----",
            "eyJhbGciOi.short",
            "if (!password) return 'missing-password-in-request';",
        ] {
            assert!(!holds_a_key(text), "{text}");
        }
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
