use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;
use turnlilt_core::answers::AnswerProblem;
use turnlilt_helper::Limit;

use crate::Surroundings;
use crate::audit::Audit;
use crate::folder::Folder;
use crate::process::{Broken, run, with_only};

const MODEL: &str = "sonnet";
const NO_MEMORY: &str = r#"{"autoMemoryEnabled":false}"#;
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
        let lines = output.bytes.split(|byte| *byte == b'\n');
        let lines: Vec<Option<Value>> = lines
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice(line).ok())
            .collect();
        if is_signed_out(lines.iter().flatten()) {
            return Err(AnswerProblem::SignedOut);
        }
        let lines: Option<Vec<Value>> = lines.into_iter().collect();
        let lines = lines.ok_or(AnswerProblem::NotWorking)?;
        if !Audit::new(folder, prompt.tools).passes(&lines) {
            return Err(AnswerProblem::NotWorking);
        }
        let result = lines.iter().rfind(|it| it["type"] == "result");
        let failed = result.is_none_or(|it| it["is_error"] == true);
        let answer = result.map(|it| &it["structured_output"]);
        Ok(answer.filter(|it| !failed && it.is_object()).cloned())
    }
}

fn is_signed_out<'a>(mut lines: impl Iterator<Item = &'a Value>) -> bool {
    lines.any(|it| {
        let says_how_to_sign_in = it["result"]
            .as_str()
            .is_some_and(|it| it.contains("/login"));
        it["error"] == "authentication_failed" || it["is_error"] == true && says_how_to_sign_in
    })
}
