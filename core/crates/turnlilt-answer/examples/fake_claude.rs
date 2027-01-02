use std::env;
use std::error::Error;
use std::fs::{self, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{self, Command, Stdio};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

struct Notes(PathBuf);

impl Notes {
    fn add(&self, name: &str, line: &str) -> io::Result<()> {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.0.join(name))?;
        writeln!(file, "{line}")
    }

    fn add_files(&self, folder: &Path) -> io::Result<()> {
        for entry in fs::read_dir(folder)? {
            let path = entry?.path();
            if path.is_dir() {
                self.add_files(&path)?;
            } else {
                self.add("files", &path.display().to_string())?;
            }
        }
        Ok(())
    }

    fn hang(&self) -> io::Result<()> {
        let stubborn = Command::new("/bin/sh")
            .args(["-c", "trap '' TERM; exec sleep 60"])
            .spawn()?;
        self.add("processes", &stubborn.id().to_string())?;
        self.add("hanging", "")?;
        thread::sleep(Duration::from_secs(60));
        Ok(())
    }
}

fn leave_a_long_result(home: &Path, folder: &Path) -> io::Result<()> {
    let name = folder
        .to_string_lossy()
        .replace(|it: char| !it.is_ascii_alphanumeric(), "-");
    let results = home
        .join(".claude/projects")
        .join(name)
        .join("s/tool-results");
    fs::create_dir_all(&results)?;
    fs::write(results.join("1.txt"), "private")
}

fn call(name: &str, input: &Value) {
    let call = json!({"caller": {"type": "direct"}, "type": "tool_use", "id": name, "name": name, "input": input});
    let result = json!({"type": "tool_result", "tool_use_id": name, "content": "text"});
    println!(
        "{}",
        json!({"type": "assistant", "message": {"content": [call]}})
    );
    println!(
        "{}",
        json!({"type": "user", "message": {"content": [result]}})
    );
}

fn facts(input: &str) -> Value {
    let (_, asked) = input.rsplit_once("talk: \"").unwrap_or_default();
    let mut facts = json!({
        "meant": asked.trim_end_matches('"'), "found": true,
        "points": ["It tries 3 times."],
        "proofs": [{"file": "src/config.ts", "line": 40, "quote": "maxAttempts: 3,"}],
        "open": [], "absent": [],
    });
    if asked.contains("unused") {
        facts["points"] = json!(["It tries 3 times.", "The other setting is not used."]);
    }
    if asked.contains("unknown") {
        facts["found"] = false.into();
    }
    facts
}

fn words(input: &str) -> Result<Value, Box<dyn Error>> {
    let (facts, refused) = input.split_once("\n\n").unwrap_or((input, ""));
    let facts: Value = serde_json::from_str(facts)?;
    let asked = facts["question"].as_str().unwrap_or_default();
    let mut say = match facts["state"].as_str() {
        Some("sure") => "We try three times.",
        Some("not sure") => "From what I can see, we try three times.",
        _ => "I don't have that right now, I'll check.",
    }
    .to_owned();
    if asked.contains("wrong always") || asked.contains("wrong once") && refused.is_empty() {
        say += " Or 5.";
    }
    if facts["wish"]
        .as_str()
        .is_some_and(|it| it.contains("maybe"))
    {
        say = format!("Maybe {say}");
    }
    Ok(json!({"say": say, "vi": "Ba lần."}))
}

fn main() -> Result<(), Box<dyn Error>> {
    let home = PathBuf::from(env::var_os("HOME").ok_or("no home")?);
    let folder = env::current_dir()?;
    let notes = Notes(home.clone());
    notes.add("processes", &process::id().to_string())?;
    let arguments: Vec<String> = env::args().skip(1).collect();
    notes.add("arguments", &arguments.join("\n"))?;
    for (name, _) in env::vars_os() {
        notes.add("variables", &name.to_string_lossy())?;
    }
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    notes.add("input", &input)?;
    notes.add_files(&folder)?;
    leave_a_long_result(&home, &folder)?;
    let has_tools = arguments.iter().any(|it| it == "Read,Grep,Glob");
    let tools = if has_tools {
        json!(["Glob", "Grep", "Read", "StructuredOutput"])
    } else {
        json!(["StructuredOutput"])
    };
    println!(
        "{}",
        json!({"type": "system", "subtype": "init", "cwd": folder, "tools": tools, "mcp_servers": []})
    );
    if input.contains("signed out") {
        let text = "Not logged in · Please run /login";
        println!(
            "{}",
            json!({"type": "result", "is_error": true, "result": text})
        );
        process::exit(1);
    }
    if input.contains(if has_tools {
        "hang first"
    } else {
        "hang later"
    }) {
        notes.hang()?;
    }
    if input.contains("not JSON") {
        println!("no JSON");
    }
    if input.contains("endless") {
        let line = [b'\n'; 1 << 16];
        loop {
            io::stdout().write_all(&line)?;
        }
    }
    if input.contains("child that stays") {
        let child = Command::new("/bin/sleep")
            .arg("60")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()?;
        notes.add("processes", &child.id().to_string())?;
    }
    if input.contains("escape") {
        call("Read", &json!({"file_path": "../outside.txt"}));
    }
    call("StructuredOutput", &json!({}));
    let answer = if has_tools {
        facts(&input)
    } else {
        words(&input)?
    };
    println!(
        "{}",
        json!({"type": "result", "is_error": false, "structured_output": answer})
    );
    Ok(())
}
