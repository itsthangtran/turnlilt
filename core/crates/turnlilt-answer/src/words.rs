use std::collections::BTreeSet;

use serde_json::json;
use turnlilt_core::UserText;
use turnlilt_core::answers::{AnswerProblem, Certainty, Facts, SpeakingStyle, Wording};
use turnlilt_helper::Limit;

use crate::claude::{Claude, Prompt};
use crate::folder::Folder;

const SYSTEM: &str = include_str!("../prompt/say.txt");
const SHAPE: &str = include_str!("../prompt/say.json");
const TRIES: u8 = 2;
const BEGINS_UNCERTAIN: &str = "from what i can see";

const fn style_rule(style: SpeakingStyle) -> &'static str {
    match style {
        SpeakingStyle::Natural => {
            "Simple & Natural: short everyday words, as to a colleague you know."
        }
        SpeakingStyle::Professional => {
            "Professional: polite and complete, as to a client. No stiff or legal words."
        }
        SpeakingStyle::Casual => "Casual: relaxed and friendly, with contractions.",
    }
}

pub(crate) fn say(
    claude: &Claude,
    empty: &Folder,
    facts: &Facts,
    style: SpeakingStyle,
    wish: &UserText,
    limit: &Limit,
    mut may_send: impl FnMut() -> bool,
) -> Result<Wording, AnswerProblem> {
    let system = SYSTEM.replace("{style}", style_rule(style));
    let input = input(facts, wish);
    let mut refused = String::new();
    for _ in 0..TRIES {
        let prompt = Prompt {
            system: &system,
            shape: SHAPE,
            tools: &[],
            input: format!("{input}{refused}"),
        };
        let answer = claude.ask(empty, prompt, limit, &mut may_send)?;
        let faults = match &answer {
            None => vec!["failed"],
            Some(it) => {
                let text = |name: &str| it[name].as_str().unwrap_or_default().trim();
                let (english, vietnamese) = (text("say"), text("vi"));
                let faults = faults(facts, english, vietnamese);
                if faults.is_empty() {
                    return Ok(Wording {
                        style,
                        english: english.into(),
                        vietnamese: vietnamese.into(),
                    });
                }
                faults
            }
        };
        refused = format!(
            "\n\nYour last words were refused by a check: {}. Say exactly the points, with all \
             their numbers, in the right state.",
            faults.join(", ")
        );
    }
    Err(AnswerProblem::NotWorking)
}

fn input(facts: &Facts, wish: &UserText) -> String {
    let state = match facts.certainty {
        Certainty::FoundInCode => "sure",
        Certainty::NotCertain => "not sure",
        Certainty::NotFound => "not found",
    };
    let points: Vec<_> = facts.points.iter().map(UserText::as_str).collect();
    let mut input = json!({"question": facts.meant.as_str(), "state": state, "points": points});
    if !wish.as_str().trim().is_empty() {
        input["wish"] = wish.as_str().into();
    }
    input.to_string()
}

fn faults(facts: &Facts, english: &str, vietnamese: &str) -> Vec<&'static str> {
    let mut known = BTreeSet::new();
    for point in &facts.points {
        known.append(&mut numbers(point.as_str()));
    }
    let said = numbers(english);
    let words = Words::new(english);
    let may_repeat = match facts.certainty {
        Certainty::NotFound => numbers(facts.meant.as_str()),
        _ => BTreeSet::new(),
    };
    let is_new = |it: &String| !known.contains(it) && !may_repeat.contains(it);
    let checks = [
        ("empty", english.is_empty() || vietnamese.is_empty()),
        ("new number", said.iter().any(is_new)),
        ("lost number", !known.is_subset(&said)),
        (
            "hedge",
            facts.certainty == Certainty::FoundInCode && words.hedge(),
        ),
        (
            "no hedge",
            facts.certainty == Certainty::NotCertain && !words.begin_uncertain(),
        ),
    ];
    let found = checks.into_iter().filter(|(_, is_there)| *is_there);
    found.map(|(name, _)| name).collect()
}

fn numbers(text: &str) -> BTreeSet<String> {
    const SMALL: [&str; 20] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [&str; 8] = [
        "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
    ];
    let mut found = BTreeSet::new();
    let mut tens: Option<usize> = None;
    for word in text
        .to_lowercase()
        .split(|it: char| !it.is_ascii_alphanumeric() && it != '.' && it != ',')
    {
        let ends_here = word.ends_with(['.', ',']);
        let word = word.trim_matches(['.', ',']);
        let small = SMALL.iter().position(|it| *it == word);
        if let Some(tens) = tens.take() {
            if let Some(ones @ 1..=9) = small {
                found.insert((tens + ones).to_string());
                continue;
            }
            found.insert(tens.to_string());
        }
        if let Some(at) = TENS.iter().position(|it| *it == word) {
            let value = (at + 2) * 10;
            if ends_here {
                found.insert(value.to_string());
            } else {
                tens = Some(value);
            }
        } else if let Some(small) = small {
            found.insert(small.to_string());
        } else if word == "twice" {
            found.insert("2".into());
        } else if word.starts_with(|it: char| it.is_ascii_digit()) {
            let without_thousands = in_digits(word);
            found.extend(without_thousands.split(',').map(plain_number));
        }
    }
    found.extend(tens.map(|it| it.to_string()));
    found.remove("1");
    found.remove("");
    found
}

fn in_digits(word: &str) -> String {
    let mut parts = word.split(',');
    let mut joined = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let is_thousands = part.len() >= 3
            && part.as_bytes()[..3].iter().all(u8::is_ascii_digit)
            && joined.ends_with(|it: char| it.is_ascii_digit());
        if !is_thousands {
            joined.push(',');
        }
        joined += part;
    }
    joined
}

fn plain_number(word: &str) -> String {
    let end = word.find(|it: char| !it.is_ascii_digit() && it != '.');
    let digits = word[..end.unwrap_or(word.len())].trim_end_matches('.');
    match digits.parse::<f64>() {
        Ok(number) => number.to_string(),
        Err(_) => digits.into(),
    }
}

const BREAK: &str = "|";

pub(crate) struct Words(String);

impl Words {
    pub(crate) fn new(text: &str) -> Self {
        let text = text.to_lowercase().replace('’', "'");
        let mut words = " ".to_owned();
        for word in text.split(|it: char| !it.is_alphanumeric() && !"',.;:!?".contains(it)) {
            let plain = word.trim_matches(|it: char| !it.is_alphanumeric());
            if !plain.is_empty() {
                words += plain;
                words += " ";
            }
            if word.ends_with([',', '.', ';', ':', '!', '?']) {
                words += BREAK;
                words += " ";
            }
        }
        Self(words)
    }

    fn have(&self, phrase: &str) -> bool {
        self.0.contains(&format!(" {phrase} "))
    }

    fn begin_uncertain(&self) -> bool {
        self.0.trim_start().starts_with(BEGINS_UNCERTAIN)
    }

    fn hedge(&self) -> bool {
        const PHRASES: [&str; 14] = [
            "i think",
            "probably",
            "maybe",
            "perhaps",
            "as far as",
            "i believe",
            "might",
            "i guess",
            "if i'm not wrong",
            "not sure",
            "not fully sure",
            "not completely sure",
            "not 100 sure",
            BEGINS_UNCERTAIN,
        ];
        PHRASES.into_iter().any(|it| self.have(it))
    }

    pub(crate) fn claim_absence(&self) -> bool {
        const ALONE: [&str; 21] = [
            "only",
            "alone",
            "solely",
            "exclusively",
            "always",
            "never",
            "none",
            "nothing",
            "nowhere",
            "nobody",
            "no one",
            "unused",
            "absent",
            "nonexistent",
            "lacks",
            "lack",
            "is missing",
            "are missing",
            "was removed",
            "were removed",
            "no such",
        ];
        const AFTER_NO_A_LIMIT: [&str; 6] = ["more", "less", "fewer", "later", "earlier", BREAK];
        const BETWEEN: [&str; 14] = [
            "yet",
            "currently",
            "actually",
            "really",
            "even",
            "ever",
            "be",
            "been",
            "being",
            "anywhere",
            "directly",
            "explicitly",
            "a",
            "any",
        ];
        const AFTER_NOT: [&str; 34] = [
            "exist",
            "exists",
            "used",
            "use",
            "uses",
            "there",
            "here",
            "present",
            "found",
            "find",
            "see",
            "defined",
            "define",
            "implemented",
            "implement",
            "supported",
            "support",
            "available",
            "included",
            "include",
            "contain",
            "configured",
            "referenced",
            "called",
            "call",
            "read",
            "have",
            "has",
            "provided",
            "provide",
            "set",
            "mentioned",
            "mention",
            "built",
        ];
        if ALONE.into_iter().any(|it| self.have(it)) {
            return true;
        }
        let words: Vec<_> = self.0.split_whitespace().collect();
        words.iter().enumerate().any(|(at, word)| {
            let mut rest = words[at + 1..].iter();
            match *word {
                "no" => rest.next().is_some_and(|it| !AFTER_NO_A_LIMIT.contains(it)),
                "not" | "never" | "cannot" => is_negated(&mut rest, &BETWEEN, &AFTER_NOT),
                _ => word.ends_with("n't") && is_negated(&mut rest, &BETWEEN, &AFTER_NOT),
            }
        })
    }
}

fn is_negated<'a>(
    rest: &mut impl Iterator<Item = &'a &'a str>,
    between: &[&str],
    negated: &[&str],
) -> bool {
    rest.find(|it| !between.contains(it))
        .is_some_and(|it| negated.contains(it))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(certainty: Certainty, points: &[&str], english: &str) -> Vec<&'static str> {
        let facts = Facts {
            meant: "Is it 90 days?".into(),
            certainty,
            points: points.iter().map(|it| (*it).into()).collect(),
            proofs: Vec::new(),
        };
        faults(&facts, english, "vi")
    }

    #[test]
    fn a_number_may_change_its_form_but_not_its_value() {
        for (points, english) in [
            ("It tries 3 times.", "We try three times."),
            ("It waits 30s.", "It waits for thirty seconds."),
            ("80% of them", "Eighty percent of them."),
            ("After 25 days", "After twenty-five days."),
            ("12,000 rows", "12000 rows"),
            ("2.50 dollars", "2.5 dollars."),
            ("It tries two times.", "It tries twice."),
            ("One of them is sent.", "It is sent."),
            ("Codes 3, 4 and 5", "Codes three, four and five."),
            ("Version 1.2.0", "It is version 1.2.0."),
        ] {
            let faults = said(Certainty::FoundInCode, &[points], english);
            assert!(faults.is_empty(), "{points}: {faults:?}");
        }
        for (points, english, fault) in [
            ("It tries 3 times.", "We try it.", "lost number"),
            ("It tries again.", "It tries 3 times.", "new number"),
            ("Version 1.2.0", "Version 1.3.0", "new number"),
            ("After 25 days", "After twenty days.", "lost number"),
        ] {
            let faults = said(Certainty::FoundInCode, &[points], english);
            assert!(faults.contains(&fault), "{points}: {faults:?}");
        }
    }

    #[test]
    fn words_sound_as_certain_as_the_facts_are() {
        use Certainty::{FoundInCode, NotCertain, NotFound};
        let is_fine = |certainty, english| said(certainty, &[], english).is_empty();
        assert!(is_fine(FoundInCode, "It retries."));
        assert!(!is_fine(FoundInCode, "I think it retries."));
        assert!(!is_fine(FoundInCode, "I'm not 100% sure, but it retries."));
        assert!(!is_fine(FoundInCode, "From what I can see, it retries."));
        assert!(is_fine(NotCertain, "From what I can see, it retries."));
        assert!(!is_fine(NotCertain, "It retries, from what I can see."));
        assert!(is_fine(NotFound, "I'll check the 90 days."));
        assert!(!is_fine(NotFound, "It is 30 days, I'll check."));
        assert!(!is_fine(NotFound, ""));
    }

    #[test]
    fn a_claim_that_something_is_not_there_is_noticed() {
        for text in [
            "There is no limit.",
            "SMS isn't supported yet.",
            "The setting exists, but it’s not used anywhere.",
            "Nothing deletes the photos.",
            "The value is never read.",
            "We don't have a retry.",
            "I can't find a test for it.",
            "The photo limit is unused.",
            "It no longer sends email.",
            "Only the office app shows it.",
            "It always waits.",
        ] {
            assert!(Words::new(text).claim_absence(), "{text}");
        }
        for text in [
            "It tries three times.",
            "A rejected number is not retried.",
            "It waits no more than 30 seconds.",
            "An event is stored without a check of its time.",
            "It is not the same for photos.",
            "Another notice follows.",
            "No, it tries three times.",
        ] {
            assert!(!Words::new(text).claim_absence(), "{text}");
        }
    }
}
