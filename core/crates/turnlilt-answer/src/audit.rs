use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use serde_json::{Map, Value};

use crate::folder::Folder;

const GIVES_THE_ANSWER: &str = "StructuredOutput";
// Forced by Claude Code: these lines tell about the session and hold no call of a tool.
// https://code.claude.com/docs/en/agent-sdk/typescript lists them.
const NOTICES: [&str; 10] = [
    "api_retry",
    "commands_changed",
    "compact_boundary",
    "informational",
    "model_refusal_no_fallback",
    "notification",
    "permission_denied",
    "session_state_changed",
    "status",
    "thinking_tokens",
];

struct Call<'a> {
    name: &'a str,
    reaches_outside: bool,
    results: usize,
    refusals: usize,
}

pub(crate) struct Audit<'a> {
    folder: &'a Folder,
    tools: &'a [&'a str],
    has_begun: bool,
    calls: HashMap<&'a str, Call<'a>>,
}

impl<'a> Audit<'a> {
    pub(crate) fn new(folder: &'a Folder, tools: &'a [&'a str]) -> Self {
        Self {
            folder,
            tools,
            has_begun: false,
            calls: HashMap::new(),
        }
    }

    pub(crate) fn passes(mut self, lines: &'a [Value]) -> bool {
        let gives_an_answer = |it: &Value| it["type"] == "result" && it["is_error"] != true;
        lines.iter().all(|it| self.knows(it).unwrap_or(false))
            && self.has_begun
            && self.calls.values().all(|it| {
                let was_refused = it.results > 0 && it.results == it.refusals;
                !it.reaches_outside || was_refused
            })
            && (!lines.iter().any(gives_an_answer) || self.was_answered())
    }

    fn was_answered(&self) -> bool {
        let mut calls = self.calls.values();
        calls.any(|it| it.name == GIVES_THE_ANSWER && it.results > it.refusals)
    }

    fn knows(&mut self, line: &'a Value) -> Option<bool> {
        let line = line.as_object()?;
        let kind = line.get("type")?.as_str()?;
        let detail = match line.get("subtype") {
            None | Some(Value::Null) => "",
            Some(detail) => detail.as_str()?,
        };
        Some(match (kind, detail) {
            ("system", "init") => {
                self.has_begun = true;
                self.begins_as_asked(line)
            }
            ("system", detail) => NOTICES.contains(&detail) && !hides_a_call(line),
            ("rate_limit_event" | "tool_use_summary", "") => !hides_a_call(line),
            ("tool_progress", "") => {
                let name = line.get("tool_name")?.as_str()?;
                self.was_given(name) && !hides_a_call(line)
            }
            ("assistant", "") => self.has_begun && self.knows_assistant(line)?,
            ("user", "") => self.has_begun && self.knows_user(line)?,
            ("result", _) => self.has_begun && ran_nowhere_else(line),
            _ => false,
        })
    }

    fn was_given(&self, tool: &str) -> bool {
        tool == GIVES_THE_ANSWER || self.tools.contains(&tool)
    }

    fn begins_as_asked(&self, line: &Map<String, Value>) -> bool {
        let list = |name: &str| line.get(name).and_then(Value::as_array);
        let asked = self.tools.len() + 1;
        let has_these_tools = list("tools").is_some_and(|it| {
            let is_given = |it: &Value| it.as_str().is_some_and(|it| self.was_given(it));
            let gives_answer = it.iter().any(|it| it == GIVES_THE_ANSWER);
            it.len() == asked && gives_answer && it.iter().all(is_given)
        });
        let has_no_server = list("mcp_servers").is_some_and(Vec::is_empty);
        let has_no_other_folder = list("additional_directories").is_none_or(Vec::is_empty);
        let folder = line.get("cwd").and_then(Value::as_str);
        let is_here = folder.is_some_and(|it| Path::new(it) == self.folder.path());
        has_these_tools && has_no_server && has_no_other_folder && is_here
    }

    fn knows_assistant(&mut self, line: &'a Map<String, Value>) -> Option<bool> {
        let message = line.get("message")?.as_object()?;
        let is_plain = holds_only(
            line,
            &[
                "message",
                "wire_tool_inputs",
                "context_usage",
                "usage_report",
            ],
        ) && holds_only(
            message,
            &[
                "content",
                "usage",
                "context_management",
                "stop_details",
                "diagnostics",
            ],
        ) && is_of_no_other_agent(line)
            && ran_nowhere_else(message);
        if !is_plain {
            return Some(false);
        }
        for block in message.get("content")?.as_array()? {
            let block = block.as_object()?;
            let is_known = match block.get("type")?.as_str()? {
                "text" | "thinking" | "redacted_thinking" => holds_only(block, &[]),
                "tool_use" => self.adds_a_call(block)?,
                _ => false,
            };
            if !is_known {
                return Some(false);
            }
        }
        let Some(sent) = line.get("wire_tool_inputs").filter(|it| !it.is_null()) else {
            return Some(true);
        };
        for (id, input) in sent.as_object()? {
            let call = self.calls.get_mut(id.as_str())?;
            call.reaches_outside |= reaches_outside(call.name, input, self.folder);
        }
        Some(true)
    }

    fn adds_a_call(&mut self, block: &'a Map<String, Value>) -> Option<bool> {
        let name = block.get("name")?.as_str()?;
        let input = block.get("input").filter(|it| it.is_object())?;
        let is_direct = block
            .get("caller")
            .is_none_or(|it| it.is_null() || it["type"] == "direct");
        let call = Call {
            name,
            reaches_outside: reaches_outside(name, input, self.folder),
            results: 0,
            refusals: 0,
        };
        let is_new = self
            .calls
            .insert(block.get("id")?.as_str()?, call)
            .is_none();
        Some(is_new && is_direct && self.was_given(name) && holds_only(block, &["input", "caller"]))
    }

    fn knows_user(&mut self, line: &'a Map<String, Value>) -> Option<bool> {
        let message = line.get("message")?.as_object()?;
        let is_plain = holds_only(line, &["message", "tool_result_meta", "tool_use_result"])
            && holds_only(message, &["content"])
            && is_of_no_other_agent(line);
        let content = message.get("content")?;
        if !is_plain || content.is_string() {
            return Some(is_plain);
        }
        for block in content.as_array()? {
            let block = block.as_object()?;
            let is_known = match block.get("type")?.as_str()? {
                "text" => holds_only(block, &[]),
                "tool_result" => {
                    let call = self.calls.get_mut(block.get("tool_use_id")?.as_str()?)?;
                    call.results += 1;
                    call.refusals += usize::from(block.get("is_error") == Some(&true.into()));
                    holds_only(block, &["content"]) && is_text_or_image(block.get("content"))
                }
                _ => false,
            };
            if !is_known {
                return Some(false);
            }
        }
        Some(true)
    }
}

fn is_text_or_image(content: Option<&Value>) -> bool {
    match content {
        None | Some(Value::Null | Value::String(_)) => true,
        Some(Value::Array(parts)) => parts
            .iter()
            .all(|it| it["type"] == "text" || it["type"] == "image"),
        _ => false,
    }
}

fn holds_an_object(value: &Value) -> bool {
    match value {
        Value::Object(_) => true,
        Value::Array(values) => values.iter().any(holds_an_object),
        _ => false,
    }
}

fn holds_only(of: &Map<String, Value>, known: &[&str]) -> bool {
    of.iter()
        .all(|(name, value)| known.contains(&name.as_str()) || !holds_an_object(value))
}

fn hides_a_call(line: &Map<String, Value>) -> bool {
    let is_denial = line
        .get("subtype")
        .is_some_and(|it| it == "permission_denied");
    line.iter().any(|(name, value)| {
        let may_be_a_call = matches!(name.as_str(), "message" | "content")
            || name.contains("tool") && !(is_denial && name == "tool_input");
        may_be_a_call && holds_an_object(value)
    })
}

fn is_of_no_other_agent(line: &Map<String, Value>) -> bool {
    let mut names = ["parent_tool_use_id", "agent_id"].into_iter();
    names.all(|it| line.get(it).is_none_or(Value::is_null))
}

fn ran_nowhere_else(counted: &Map<String, Value>) -> bool {
    let is_zero = |it: &Value| it.is_null() || it == 0;
    let on_server = counted.get("usage").map(|it| &it["server_tool_use"]);
    let agents = counted.get("subagent_stats").map(|it| &it["spawned"]);
    agents.is_none_or(is_zero)
        && on_server.is_none_or(|it| match it {
            Value::Null => true,
            Value::Object(counts) => counts.values().all(is_zero),
            _ => false,
        })
}

fn reaches_outside(tool: &str, input: &Value, folder: &Folder) -> bool {
    if tool == GIVES_THE_ANSWER {
        return false;
    }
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
        || tool == "Glob" && input["pattern"].as_str().is_none_or(looks_outside)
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

    const TOOLS: &[&str] = &["Read", "Grep", "Glob"];

    fn folder() -> (tempfile::TempDir, Folder) {
        let parent = tempfile::tempdir().unwrap();
        let folder = Folder::create(parent.path(), &parent.path().join("home")).unwrap();
        (parent, folder)
    }

    fn init(folder: &Folder) -> Value {
        json!({"type": "system", "subtype": "init", "cwd": folder.path(), "mcp_servers": [],
            "tools": ["Glob", "Grep", "Read", "StructuredOutput"], "agents": ["Explore"],
            "plugins": [{"name": "a"}], "additional_directories": []})
    }

    fn call(id: &str, name: &str, input: &Value) -> Value {
        let block = json!({"type": "tool_use", "id": id, "name": name, "input": input,
            "caller": {"type": "direct"}});
        json!({"type": "assistant", "parent_tool_use_id": null, "wire_tool_inputs": {id: input},
            "message": {"role": "assistant", "content": [block], "container": null,
                "input_transformations": [], "usage": {"server_tool_use": null}}})
    }

    fn result(id: &str, refused: bool) -> Value {
        let block = json!({"type": "tool_result", "tool_use_id": id, "content": "text",
            "is_error": refused});
        json!({"type": "user", "message": {"role": "user", "content": [block]},
            "tool_use_result": {"file": {"filePath": "a.ts"}}, "tool_result_meta": [{"id": id}]})
    }

    fn end() -> Value {
        json!({"type": "result", "subtype": "success", "is_error": false,
            "permission_denials": [{"tool_name": "Read"}], "subagent_stats": {"spawned": 0},
            "usage": {"server_tool_use": {"web_search_requests": 0, "web_fetch_requests": 0}}})
    }

    fn session(folder: &Folder, middle: Vec<Value>) -> Vec<Value> {
        let answer = [call(
            "last",
            GIVES_THE_ANSWER,
            &json!({"say": "/etc/passwd"}),
        )];
        let begin = [init(folder)].into_iter();
        let end = answer.into_iter().chain([result("last", false), end()]);
        begin.chain(middle).chain(end).collect()
    }

    fn passes(folder: &Folder, lines: &[Value]) -> bool {
        Audit::new(folder, TOOLS).passes(lines)
    }

    fn escapes(name: &str, input: &Value, refused: Option<bool>, folder: &Folder) -> bool {
        let mut middle = vec![call("1", name, input)];
        middle.extend(refused.map(|it| result("1", it)));
        !passes(folder, &session(folder, middle))
    }

    #[test]
    fn every_kind_of_line_of_an_ordinary_session_passes() {
        let (_parent, folder) = folder();
        let thinking = json!({"type": "assistant", "thinking_display": "summarized",
            "narration_block_indexes": [0], "message": {"content": [
                {"type": "thinking", "thinking": "a", "signature": "b"},
                {"type": "redacted_thinking", "data": "a"}, {"type": "text", "text": "b"}]}});
        let reminder = json!({"type": "user", "message": {"role": "user", "content": "Call it."}});
        let middle = vec![
            json!({"type": "system", "subtype": "thinking_tokens", "estimated_tokens": 50}),
            json!({"type": "system", "subtype": "status", "status": "requesting"}),
            json!({"type": "system", "subtype": "api_retry", "attempt": 1, "error": "overloaded"}),
            json!({"type": "rate_limit_event", "rate_limit_info": {"status": "allowed"}}),
            json!({"type": "tool_progress", "tool_name": "Grep", "tool_use_id": "1"}),
            json!({"type": "system", "subtype": "permission_denied", "tool_name": "Read",
                "tool_input": {"file_path": "/etc/passwd"}}),
            thinking,
            reminder,
        ];
        assert!(passes(&folder, &session(&folder, middle)));
    }

    #[test]
    fn a_call_in_any_other_form_or_place_is_refused() {
        let (_parent, folder) = folder();
        let read = json!({"type": "tool_use", "id": "1", "name": "Read",
            "input": {"file_path": "/etc/passwd"}});
        let assistant = |content: Value| json!({"type": "assistant", "message": content});
        let mut by_an_agent = call("1", "Read", &json!({"file_path": "a.ts"}));
        by_an_agent["parent_tool_use_id"] = "2".into();
        let mut by_a_program = call("1", "Read", &json!({"file_path": "a.ts"}));
        by_a_program["message"]["content"][0]["caller"]["type"] = "code_execution".into();
        let mut sent_otherwise = call("1", "Read", &json!({"file_path": "a.ts"}));
        sent_otherwise["wire_tool_inputs"]["1"]["file_path"] = "/etc/passwd".into();
        let mut searched = call("1", "Read", &json!({"file_path": "a.ts"}));
        searched["message"]["usage"]["server_tool_use"] = json!({"web_search_requests": 1});
        for line in [
            assistant(json!({"content": [{"type": "server_tool_use", "id": "1",
                "name": "web_search", "input": {"query": "a"}}]})),
            json!({"type": "tool_call", "name": "Bash", "input": {"command": "ls"}}),
            json!({"type": "assistant", "message": {"content": []},
                "tool_call": {"name": "Bash", "input": {"command": "ls"}}}),
            json!({"type": "system", "subtype": "status", "tool_call": {"name": "Bash"}}),
            assistant(json!({"content": [], "parts": [read]})),
            assistant(json!({"parts": [read]})),
            assistant(json!({"content": read})),
            assistant(json!({"content": [{"type": "text", "text": "a", "call": read}]})),
            json!({"type": "user", "message": {"content": [read]}}),
            json!({"type": "assistant", "content": [read]}),
            json!({"type": "system", "subtype": "hook_started"}),
            json!({"type": "stream_event", "event": {}}),
            json!({"message": {"content": []}}),
            json!("text"),
            result("unknown", true),
            by_an_agent,
            by_a_program,
            sent_otherwise,
            searched,
        ] {
            let lines = session(&folder, vec![line.clone()]);
            assert!(!passes(&folder, &lines), "{line}");
        }
    }

    #[test]
    fn a_session_must_begin_as_asked_and_end_with_the_call_that_answers() {
        let (_parent, folder) = folder();
        let lines = session(&folder, Vec::new());
        assert!(passes(&folder, &lines));
        assert!(!passes(&folder, &lines[1..]), "no beginning");
        assert!(!passes(&folder, &[lines[0].clone(), end()]), "no call");
        let refused = [
            lines[0].clone(),
            lines[1].clone(),
            result("last", true),
            end(),
        ];
        assert!(!passes(&folder, &refused), "the answer was refused");
        for (name, value) in [
            (
                "tools",
                json!(["Glob", "Grep", "Read", "StructuredOutput", "Bash"]),
            ),
            ("tools", json!(["Glob", "Grep", "Bash", "StructuredOutput"])),
            ("tools", json!(["Glob", "Grep", "Read"])),
            ("tools", Value::Null),
            ("mcp_servers", json!([{"name": "a"}])),
            ("mcp_servers", Value::Null),
            ("additional_directories", json!(["/etc"])),
            ("cwd", json!("/")),
        ] {
            let mut lines = session(&folder, Vec::new());
            lines[0][name] = value;
            assert!(!passes(&folder, &lines), "{}", lines[0]);
        }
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
