use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use turnlilt_core::answers::AnswerProblem;
use turnlilt_helper::Limit;

use crate::Surroundings;
use crate::folder::Folder;
use crate::process::{Broken, run, with_only};

const MODEL: &str = "sonnet";
const NO_MEMORY: &str = r#"{"autoMemoryEnabled":false}"#;
const GIVES_THE_ANSWER: &str = "StructuredOutput";
pub(crate) const TOOLS_THAT_READ: &[&str] = &["Read", "Grep", "Glob"];

pub(crate) struct Prompt<'a> {
    pub system: &'a str,
    pub shape: &'a str,
    pub tools: &'a [&'a str],
    pub input: String,
}

pub(crate) struct Claude<'a> {
    program: PathBuf,
    surroundings: &'a Surroundings,
}

pub(crate) fn program_in(places: &[PathBuf]) -> Option<PathBuf> {
    let can_run = |it: &PathBuf| {
        fs::metadata(it).is_ok_and(|it| it.is_file() && it.permissions().mode() & 0o111 != 0)
    };
    places.iter().map(|it| it.join("claude")).find(can_run)
}

impl<'a> Claude<'a> {
    pub(crate) fn find(surroundings: &'a Surroundings) -> Result<Self, AnswerProblem> {
        let program = program_in(&surroundings.programs).ok_or(AnswerProblem::NotInstalled)?;
        Ok(Self {
            program,
            surroundings,
        })
    }

    pub(crate) fn ask(
        &self,
        folder: &Folder,
        prompt: Prompt,
        limit: &Limit,
        may_send: impl FnOnce() -> bool,
    ) -> Result<Option<Value>, AnswerProblem> {
        let mut command = Command::new(&self.program);
        with_only(&mut command, self.surroundings)
            .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
            .env("DISABLE_ERROR_REPORTING", "1")
            .current_dir(folder.path())
            .args(["-p", "--restricted", "--strict-mcp-config"])
            .args(["--disable-slash-commands", "--no-chrome"])
            .args(["--no-session-persistence", "--verbose"])
            .args(["--tools", &prompt.tools.join(",")])
            .args(["--settings", NO_MEMORY, "--model", MODEL])
            .args(["--output-format", "stream-json"])
            .args(["--json-schema", prompt.shape.trim()])
            .args(["--system-prompt", prompt.system]);
        let output = run(&mut command, prompt.input, limit, may_send);
        folder.forget_session();
        let output = output.map_err(|broken| match broken {
            Broken::OutOfTime => AnswerProblem::TookTooLong,
            Broken::Failed => AnswerProblem::NotWorking,
        })?;
        let lines: Vec<Value> = output
            .bytes
            .split(|byte| *byte == b'\n')
            .filter_map(|line| serde_json::from_slice(line).ok())
            .collect();
        if has_escaped(&lines, folder, prompt.tools) {
            return Err(AnswerProblem::NotWorking);
        }
        let result = lines.iter().rfind(|it| it["type"] == "result");
        let failed = result.is_none_or(|it| it["is_error"] == true);
        if failed && is_signed_out(&lines) {
            return Err(AnswerProblem::SignedOut);
        }
        let answer = result.map(|it| &it["structured_output"]);
        Ok(answer.filter(|it| !failed && it.is_object()).cloned())
    }
}

fn is_signed_out(lines: &[Value]) -> bool {
    lines.iter().any(|it| {
        let says_how_to_sign_in = it["result"]
            .as_str()
            .is_some_and(|it| it.contains("/login"));
        it["error"] == "authentication_failed" || says_how_to_sign_in
    })
}

fn has_escaped(lines: &[Value], folder: &Folder, tools: &[&str]) -> bool {
    let blocks = || {
        let contents = lines.iter().map(|it| &it["message"]["content"]);
        contents.filter_map(Value::as_array).flatten()
    };
    let was_refused = |id: &Value| {
        let results =
            || blocks().filter(move |it| it["type"] == "tool_result" && it["tool_use_id"] == *id);
        results().next().is_some() && results().all(|it| it["is_error"] == true)
    };
    let mut calls = blocks().filter(|it| it["type"] == "tool_use");
    calls.any(|call| match call["name"].as_str() {
        Some(GIVES_THE_ANSWER) => false,
        Some(name) if tools.contains(&name) => {
            reaches_outside(call, folder) && !was_refused(&call["id"])
        }
        _ => true,
    })
}

fn reaches_outside(call: &Value, folder: &Folder) -> bool {
    let input = &call["input"];
    let is_outside = |place: &Value| match place {
        Value::Null => false,
        Value::String(place) => !is_inside(place, folder),
        _ => true,
    };
    let looks_outside = |pattern: &str| {
        let is_elsewhere = pattern.starts_with(['/', '~']) && !is_inside(pattern, folder);
        let mut choices = ["{/", ",/", "{~", ",~"].into_iter();
        let mut parts = pattern.split(['/', '{', '}', ',']);
        is_elsewhere || choices.any(|it| pattern.contains(it)) || parts.any(|it| it == "..")
    };
    is_outside(&input["file_path"])
        || is_outside(&input["path"])
        || call["name"] == "Glob" && input["pattern"].as_str().is_none_or(looks_outside)
}

fn is_inside(place: &str, folder: &Folder) -> bool {
    let place = resolved(folder.path(), place);
    let is_long_result = place
        .strip_prefix(folder.kept())
        .is_ok_and(|it| it.iter().any(|it| it == "tool-results"));
    place.starts_with(folder.path()) || is_long_result
}

pub(crate) fn resolved(folder: &Path, place: &str) -> PathBuf {
    // Forced by Claude Code: it reads `~` as the home folder.
    if place.trim_start().starts_with('~') {
        return place.into();
    }
    let mut path = PathBuf::new();
    for part in folder.join(place).components() {
        match part {
            Component::ParentDir => {
                path.pop();
            }
            part => path.push(part),
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn folder() -> (tempfile::TempDir, Folder) {
        let parent = tempfile::tempdir().unwrap();
        let folder = Folder::create(parent.path(), &parent.path().join("home")).unwrap();
        (parent, folder)
    }

    fn escapes(name: &str, input: &Value, refused: Option<bool>, folder: &Folder) -> bool {
        let call = json!({"type": "tool_use", "id": "1", "name": name, "input": input});
        let mut lines = vec![json!({"type": "assistant", "message": {"content": [call]}})];
        if let Some(refused) = refused {
            let result = json!({"type": "tool_result", "tool_use_id": "1", "is_error": refused});
            lines.push(json!({"type": "user", "message": {"content": [result]}}));
        }
        has_escaped(&lines, folder, TOOLS_THAT_READ)
    }

    #[test]
    fn calls_in_the_copy_and_reads_of_own_long_results_are_fine() {
        let (_parent, folder) = folder();
        let inside = folder.path().join("src/a.ts");
        let long = folder.kept().join("session/tool-results/toolu_1.txt");
        for (name, input) in [
            ("Read", json!({"file_path": inside})),
            ("Read", json!({"file_path": "src/../a.ts"})),
            ("Read", json!({"file_path": long})),
            ("Grep", json!({"pattern": "../../etc", "glob": "*.ts"})),
            ("Glob", json!({"pattern": "**/*.{ts,md}"})),
            ("Glob", json!({"pattern": inside})),
            ("StructuredOutput", json!({"say": "/etc/passwd"})),
        ] {
            assert!(!escapes(name, &input, Some(false), &folder), "{input}");
        }
    }

    #[test]
    fn a_call_outside_escapes_unless_it_was_refused() {
        let (_parent, folder) = folder();
        let beside = format!("{}-other/a.ts", folder.path().display());
        let memory = folder.kept().join("memory/a.md");
        for (name, input) in [
            ("Read", json!({"file_path": "../a.ts"})),
            ("Read", json!({"file_path": "src/../../a.ts"})),
            ("Read", json!({"file_path": beside})),
            ("Read", json!({"file_path": "~/.ssh/config"})),
            ("Read", json!({"file_path": memory})),
            ("Grep", json!({"pattern": "a", "path": "/etc"})),
            ("Glob", json!({"pattern": "/etc/*"})),
            ("Glob", json!({"pattern": "{..,src}/*"})),
            ("Glob", json!({"pattern": "{/etc,src}/*"})),
            ("Glob", json!({"pattern": "*", "path": ".."})),
        ] {
            assert!(escapes(name, &input, Some(false), &folder), "{input}");
            assert!(escapes(name, &input, None, &folder), "{input}");
            assert!(!escapes(name, &input, Some(true), &folder), "{input}");
        }
    }

    #[test]
    fn a_tool_that_was_not_given_escapes_even_if_it_was_refused() {
        let (_parent, folder) = folder();
        for name in ["Bash", "WebFetch", "Write", "mcp__x__y"] {
            assert!(escapes(name, &json!({}), Some(true), &folder), "{name}");
        }
    }
}
