use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use turnlilt_core::answers::{AnswerProblem, Certainty, Facts, Proof, Question};
use turnlilt_core::session::Source;
use turnlilt_helper::Limit;

use crate::audit::resolved;
use crate::claude::{Claude, Prompt, TOOLS_THAT_READ};
use crate::folder::Folder;
use crate::words::Words;

const SYSTEM: &str = include_str!("../prompt/find.txt");
const SHAPE: &str = include_str!("../prompt/find.json");
const SHORTEST_QUOTE: usize = 6;

pub(crate) fn find(
    claude: &Claude,
    project: &Folder,
    question: &Question,
    limit: &Limit,
    may_send: impl FnOnce() -> bool,
) -> Result<Facts, AnswerProblem> {
    let prompt = Prompt {
        system: SYSTEM,
        shape: SHAPE,
        tools: TOOLS_THAT_READ,
        input: input(question),
    };
    let answer = claude.ask(project, prompt, limit, may_send)?;
    answer
        .and_then(|it| read(&it, project.path()))
        .ok_or(AnswerProblem::NotWorking)
}

fn input(question: &Question) -> String {
    let mut input = "<talk>\n".to_owned();
    for spoken in &question.talk {
        input += match spoken.source {
            Source::Microphone => "You: ",
            Source::SystemAudio => "Others: ",
        };
        input += spoken.text.as_str();
        input += "\n";
    }
    input += "</talk>\n\nThe question, asked at the end of this talk: \"";
    input += question.sentence.as_str();
    input += "\"";
    input
}

fn read(answer: &Value, project: &Path) -> Option<Facts> {
    let texts = |name: &str| {
        let texts = answer[name].as_array()?.iter().map(Value::as_str);
        texts.collect::<Option<Vec<_>>>()
    };
    let (points, open, absent) = (texts("points")?, texts("open")?, texts("absent")?);
    let meant = answer["meant"].as_str()?.into();
    if !answer["found"].as_bool()? || points.is_empty() {
        return Some(Facts {
            meant,
            certainty: Certainty::NotFound,
            points: Vec::new(),
            proofs: Vec::new(),
        });
    }
    let quotes = answer["proofs"].as_array()?;
    let proofs: Vec<_> = quotes.iter().filter_map(|it| proof(it, project)).collect();
    let is_proven = !proofs.is_empty() && proofs.len() == quotes.len();
    let claims_absence =
        !absent.is_empty() || points.iter().any(|it| Words::new(it).claim_absence());
    Some(Facts {
        meant,
        certainty: if is_proven && open.is_empty() && !claims_absence {
            Certainty::FoundInCode
        } else {
            Certainty::NotCertain
        },
        points: points.into_iter().map(Into::into).collect(),
        proofs,
    })
}

fn proof(quote: &Value, project: &Path) -> Option<Proof> {
    let file = resolved(project, quote["file"].as_str()?);
    let below: PathBuf = file.strip_prefix(project).ok()?.into();
    let (text, claimed) = (quote["quote"].as_str()?.trim(), quote["line"].as_u64());
    if text.chars().count() < SHORTEST_QUOTE {
        return None;
    }
    let line = line_of(
        text,
        &fs::read_to_string(&file).ok()?,
        claimed.unwrap_or_default(),
    )?;
    Some(Proof {
        file: below,
        line,
        quote: text.into(),
    })
}

fn line_of(quote: &str, file: &str, claimed: u64) -> Option<u32> {
    let quote = quote.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut flat = String::with_capacity(file.len());
    let mut line_starts = Vec::new();
    for (line, number) in file.split('\n').zip(1_u32..) {
        line_starts.push((flat.len(), number));
        for word in line.split_whitespace() {
            flat += word;
            flat += " ";
        }
    }
    flat.match_indices(&quote)
        .map(|(at, _)| {
            let next = line_starts.partition_point(|(start, _)| *start <= at);
            line_starts[next - 1].1
        })
        .min_by_key(|line| u64::from(*line).abs_diff(claimed))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const FILE: &str = "export const config = {\n  maxAttempts: 3,\n\n  retry: {\n    wait:   2000,\n  },\n  maxAttempts: 3,\n};\n";

    fn project() -> tempfile::TempDir {
        let project = tempfile::tempdir().unwrap();
        fs::create_dir(project.path().join("src")).unwrap();
        fs::write(project.path().join("src/config.ts"), FILE).unwrap();
        project
    }

    fn answer(change: impl FnOnce(&mut Value)) -> Value {
        let mut answer = json!({
            "meant": "How often?", "found": true, "points": ["It tries three times."],
            "proofs": [{"file": "src/config.ts", "line": 99, "quote": "maxAttempts: 3,"}],
            "open": [], "absent": [],
        });
        change(&mut answer);
        answer
    }

    fn certainty(change: impl FnOnce(&mut Value)) -> Certainty {
        let project = project();
        let facts = read(&answer(change), project.path());
        facts.expect("a whole answer").certainty
    }

    #[test]
    fn only_a_proven_answer_without_anything_open_or_absent_is_found_in_the_code() {
        use Certainty::{FoundInCode, NotCertain, NotFound};
        assert_eq!(certainty(|_| {}), FoundInCode);
        for (name, value) in [
            ("open", json!(["the other service"])),
            ("absent", json!(["nothing else retries"])),
            ("proofs", json!([])),
            (
                "points",
                json!(["It tries three times.", "There is no limit."]),
            ),
        ] {
            assert_eq!(certainty(|it| it[name] = value), NotCertain, "{name}");
        }
        assert_eq!(certainty(|it| it["found"] = false.into()), NotFound);
        assert_eq!(certainty(|it| it["points"] = json!([])), NotFound);
    }

    #[test]
    fn one_quote_that_is_not_there_makes_it_uncertain_and_is_not_shown() {
        for (file, quote) in [
            ("src/config.ts", "maxAttempts: 4,"),
            ("src/other.ts", "maxAttempts: 3,"),
            ("../config.ts", "maxAttempts: 3,"),
            ("src/config.ts", "3,"),
        ] {
            let project = project();
            let made_up = json!({"file": file, "line": 2, "quote": quote});
            let add = |it: &mut Value| it["proofs"].as_array_mut().unwrap().push(made_up);
            let facts = read(&answer(add), project.path()).unwrap();
            assert_eq!(facts.certainty, Certainty::NotCertain, "{file} {quote}");
            assert_eq!(facts.proofs.len(), 1);
        }
    }

    #[test]
    fn an_answer_with_a_missing_part_is_none() {
        let project = project();
        for name in ["meant", "found", "points", "proofs", "open", "absent"] {
            let without = answer(|it| it[name] = Value::Null);
            assert!(read(&without, project.path()).is_none(), "{name}");
        }
    }

    #[test]
    fn the_line_is_the_real_one() {
        for (quote, claimed, line) in [
            ("maxAttempts: 3,", 1, Some(2)),
            ("maxAttempts: 3,", 99, Some(7)),
            ("wait: 2000,", 1, Some(5)),
            ("retry: {\n  wait: 2000,", 50, Some(4)),
            ("wait: 200,", 5, None),
        ] {
            assert_eq!(line_of(quote, FILE, claimed), line, "{quote}");
        }
    }

    #[test]
    fn a_full_path_in_the_copy_becomes_one_below_the_project() {
        let project = project();
        let file = project.path().join("src/config.ts");
        let facts = read(
            &answer(|it| it["proofs"][0]["file"] = json!(file)),
            project.path(),
        );
        assert_eq!(facts.unwrap().proofs[0].file, Path::new("src/config.ts"));
    }
}
