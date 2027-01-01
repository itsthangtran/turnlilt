use std::ops::Range;

pub(super) const FEWEST_WORDS: usize = 4;

const MOST_WORDS_MORE_OR_FEWER: usize = 3;

const ABBREVIATIONS: [&str; 16] = [
    "e.g", "i.e", "mr", "mrs", "ms", "dr", "prof", "st", "vs", "approx", "inc", "ltd", "jr", "sr",
    "fig", "dept",
];

const HESITATIONS: [&str; 2] = ["um", "uh"];

const BEGIN_A_CLAUSE: [&str; 2] = ["but", "so"];

const BEGIN_A_CLAUSE_WITH_A_SUBJECT: [&str; 2] = ["and", "because"];

const SUBJECTS: [&str; 15] = [
    "i", "we", "you", "he", "she", "it", "they", "this", "that", "there", "if", "then", "what",
    "when", "let",
];

/// The sentences of a text, in order. Only the last one can be without its end.
pub fn split(text: &str) -> Vec<&str> {
    pieces(text, sentence_end)
}

/// The lines of a text: its sentences, and the clauses of those that go on with "but", "so", "and we".
/// People can talk for a long time without the end of a sentence.
pub fn lines(text: &str) -> Vec<&str> {
    pieces(text, line_end)
}

fn pieces(text: &str, end_of: impl Fn(&str, usize) -> Option<usize>) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut rest = text.trim();
    let mut from = 0;
    while let Some(end) = end_of(rest, from) {
        from = end;
        if rest[..end].split_whitespace().count() < FEWEST_WORDS && end < rest.len() {
            continue;
        }
        pieces.push(&rest[..end]);
        rest = rest[end..].trim_start();
        from = 0;
    }
    if !rest.is_empty() {
        pieces.push(rest);
    }
    pieces
}

fn place_of_part(text: &str, from: usize, part: &str) -> Option<usize> {
    Some(from + text[from..].find(part)?)
}

fn sentence_end(text: &str, from: usize) -> Option<usize> {
    end(text, from, |_, _| false)
}

fn line_end(text: &str, from: usize) -> Option<usize> {
    end(text, from, |before, next| {
        words(before).len() >= FEWEST_WORDS && is_next_clause(next)
    })
}

fn is_next_clause(next: &str) -> bool {
    let spoken = places(next).map(|(_, word)| word);
    let mut spoken = spoken.filter(|it| !is_hesitation(it));
    let (Some(first), Some(second)) = (spoken.next(), spoken.next()) else {
        return false;
    };
    let subject = second.split_once('\'').map_or(&*second, |it| it.0);
    BEGIN_A_CLAUSE.contains(&&*first)
        || BEGIN_A_CLAUSE_WITH_A_SUBJECT.contains(&&*first) && SUBJECTS.contains(&subject)
}

fn end(text: &str, from: usize, is_clause: impl Fn(&str, &str) -> bool) -> Option<usize> {
    let mut words = from;
    for word in text[from..].split_whitespace() {
        let start = place_of_part(text, words, word)?;
        words = start + word.len();
        let bare = word.trim_end_matches(['"', '”', '’', '\'', ')']);
        let ends = match bare.chars().next_back() {
            Some('?' | '!') => true,
            Some('.' | '…') => !is_abbreviation(bare) && !is_written_small(&text[words..]),
            Some(',') => is_clause(&text[..words], &text[words..]),
            _ => false,
        };
        if ends {
            return Some(words);
        }
    }
    None
}

/// Whether the next word has a small first letter that means something. The engine writes "um" small
/// also at the start of a sentence.
pub fn is_written_small(next: &str) -> bool {
    let next = next.trim_start();
    let first = next.split_whitespace().next().map_or("", bare);
    next.starts_with(char::is_lowercase) && !is_hesitation(first)
}

fn is_hesitation(word: &str) -> bool {
    HESITATIONS.contains(&word)
}

fn is_abbreviation(word: &str) -> bool {
    let word = word.trim_end_matches('.');
    let word = word.trim_start_matches(['"', '“', '‘', '\'', '(']);
    let mut letters = word.chars();
    let is_initial = letters
        .next()
        .is_some_and(|it| it.is_uppercase() && it != 'I')
        && letters.next().is_none();
    is_initial || ABBREVIATIONS.iter().any(|it| it.eq_ignore_ascii_case(word))
}

/// The words without case and punctuation. A sign that changes the meaning, as in "50%", stays.
pub fn words(text: &str) -> Vec<String> {
    places(text).map(|(_, word)| word).collect()
}

fn places(text: &str) -> impl Iterator<Item = (usize, String)> {
    let mut from = 0;
    let words = text.split_whitespace().filter_map(move |word| {
        let start = place_of_part(text, from, word)?;
        from = start + word.len();
        Some((start, bare(word).replace('’', "'").to_lowercase()))
    });
    words.filter(|(_, word)| word.contains(char::is_alphanumeric))
}

/// A word without the signs around it.
pub fn bare(word: &str) -> &str {
    word.trim_matches(|it: char| ".,?!;:…\"“”‘’'()–—".contains(it))
}

/// Whether a finished line has all the words of a piece of the final text. The segment can end inside
/// of a sentence that was already whole, so the `last` piece can have fewer. Fewer than four words
/// are no sign of that, because many sentences begin with them.
pub fn is_same(line: &[String], piece: &[String], is_last: bool) -> bool {
    line == piece || is_last && piece.len() >= FEWEST_WORDS && line.starts_with(piece)
}

/// Where a line is in the final text of its segment: one or more whole lines with its words.
/// `before` is how many words came before the line, for words that were said twice. `None` when the
/// final text has other words, or has them inside of a longer sentence, which can mean the opposite.
pub fn find(text: &str, line: &str, before: usize) -> Option<Range<usize>> {
    let line = words(line);
    if line.is_empty() {
        return None;
    }
    let mut from = 0;
    let mut spoken = Vec::new();
    let mut ends = Vec::new();
    for piece in lines(text) {
        let start = place_of_part(text, from, piece)?;
        from = start + piece.len();
        spoken.extend(words(piece));
        ends.push((start..from, spoken.len()));
    }
    let mut best = None;
    let mut first = 0_usize;
    for (index, (range, _)) in ends.iter().enumerate() {
        let distance = first.abs_diff(before);
        let last = ends[index..]
            .iter()
            .find(|(_, end)| *end >= first + line.len());
        let same = last.filter(|(_, end)| spoken[first..*end] == line);
        let is_last = index + 1 == ends.len();
        let is_cut = is_last
            && distance <= MOST_WORDS_MORE_OR_FEWER
            && is_same(&line, &spoken[first..], true);
        if let Some((last, _)) = same.or(is_cut.then_some(&ends[index]))
            && best.as_ref().is_none_or(|(least, _)| distance < *least)
        {
            best = Some((distance, range.start..last.end));
        }
        first = ends[index].1;
    }
    best.map(|(_, range)| range)
}

/// What comes after these words. The engine can have added or removed a few of them since, so the
/// place is where the last two are, and only without them where the count says.
pub fn after<'a>(text: &'a str, known: &[String]) -> &'a str {
    let mut rest = text.trim_start();
    let mut read = Vec::new();
    let mut best = (usize::MAX, "");
    let last = &known[known.len().saturating_sub(2)..];
    loop {
        let distance = read.len().abs_diff(known.len());
        let is_place = distance <= MOST_WORDS_MORE_OR_FEWER && read.ends_with(last);
        let cost = distance
            + if is_place {
                0
            } else {
                MOST_WORDS_MORE_OR_FEWER + 1
            };
        if cost < best.0 {
            best = (cost, rest);
        }
        if rest.is_empty() || read.len() > known.len() + MOST_WORDS_MORE_OR_FEWER {
            return best.1;
        }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        read.extend(words(&rest[..end]));
        rest = rest[end..].trim_start();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_a_sentence() {
        assert_eq!(
            split("The budget is too high. Can we move it? I would like that! And then"),
            [
                "The budget is too high.",
                "Can we move it?",
                "I would like that!",
                "And then",
            ]
        );
        assert!(split("  ").is_empty());
        assert_eq!(
            split("no signs at all in this one"),
            ["no signs at all in this one"]
        );
    }

    #[test]
    fn a_full_stop_inside_a_sentence_does_not_end_it() {
        for text in [
            "Version 1.2 and v2.3 need config.json and node.js to run",
            "We ship to e.g. Berlin and i.e. Munich as before",
            "Please ask Dr. Smith or J. Miller about it first",
            "It grew by approx. 4.5 percent vs. last year",
            "They meet at 5 p.m. on the third floor today",
        ] {
            assert_eq!(split(text), [text]);
        }
        assert_eq!(
            split("He said “ship it now.” Then he left."),
            ["He said “ship it now.”", "Then he left.",]
        );
        assert_eq!(
            split("It was not only I. We have seven of 7. Done with that now."),
            [
                "It was not only I.",
                "We have seven of 7.",
                "Done with that now.",
            ]
        );
    }

    #[test]
    fn a_hesitation_in_small_letters_can_begin_a_sentence() {
        assert_eq!(
            split("That is the power option. um, the first one is a battery. uh we have two"),
            [
                "That is the power option.",
                "um, the first one is a battery.",
                "uh we have two",
            ]
        );
        for text in [
            "That is the power option, um, the first one",
            "That is the power option. umbrellas are another",
        ] {
            assert_eq!(split(text), [text]);
        }
    }

    #[test]
    fn a_long_sentence_has_a_line_for_each_clause() {
        for (text, expected) in [
            (
                "I started with something very basic, so just so you know it",
                &[
                    "I started with something very basic,",
                    "so just so you know it",
                ][..],
            ),
            (
                "They look quite nice, um, but, uh, we never used them. And then",
                &[
                    "They look quite nice,",
                    "um, but, uh, we never used them.",
                    "And then",
                ],
            ),
            (
                "You shake it a bit, and it's on again",
                &["You shake it a bit,", "and it's on again"],
            ),
            (
                "We have plastic and rubber, and wood for the case",
                &["We have plastic and rubber, and wood for the case"],
            ),
            ("Okay, so we start", &["Okay, so we start"]),
            (
                "We could use both of them, but",
                &["We could use both of them, but"],
            ),
        ] {
            assert_eq!(lines(text), expected);
            assert_eq!(
                split("It is one, but it is long. Yes")[0],
                "It is one, but it is long."
            );
        }
    }

    #[test]
    fn a_very_short_sentence_joins_the_next_one() {
        assert_eq!(
            split("Yes. Okay. I would start with the tests. Fine."),
            ["Yes. Okay. I would start with the tests.", "Fine.",]
        );
        assert_eq!(split("Yes. Okay."), ["Yes. Okay."]);
        assert_eq!(split("Yes. I"), ["Yes. I"]);
    }

    #[test]
    fn only_words_and_signs_with_a_meaning_count() {
        assert_eq!(
            words("“We’re done, Tom – at 50%.”"),
            ["we're", "done", "tom", "at", "50%"]
        );
        assert_ne!(words("version 1.2"), words("version 12"));
        assert_ne!(words("-5"), words("5"));
    }

    #[test]
    fn a_line_is_found_in_the_final_text_by_its_words() {
        let text =
            "We shipped it now. QA starts right after. Please say it now. Please say it now – ok.";
        for (line, before, start, found) in [
            ("We shipped, it now!", 0, 0, "We shipped it now."),
            (
                "we shipped it now, QA starts right after",
                0,
                0,
                "We shipped it now. QA starts right after.",
            ),
            ("Please say it now.", 8, 42, "Please say it now."),
            ("Please say it now OK", 12, 61, "Please say it now – ok."),
        ] {
            let range = find(text, line, before).unwrap();
            assert_eq!((range.start, &text[range]), (start, found));
        }
        let twice = "Please say it now. Please say it now.";
        assert_eq!(find(twice, "please say it now", 0), Some(0..18));
        assert_eq!(find(twice, "please say it now", 4), Some(19..37));
        let short = "I agree with all of it. Yes, okay.";
        let found = find(short, "Yes okay.", 6);
        assert_eq!(found, Some(24..short.len()), "short, but whole");
        let means_the_opposite = "I don't think that is right for us. We agree on it.";
        for line in [
            "That is right for us.",
            "I don't think",
            "right for us. We agree on it.",
        ] {
            assert_eq!(find(means_the_opposite, line, 3), None, "{line}");
        }
        let cut = "They all agreed on it. We wait for the new";
        let whole = "We wait for the new build.";
        assert_eq!(find(cut, whole, 5), Some(23..cut.len()));
        assert_eq!(find(cut, whole, 9), None, "too far away");
        for other in ["We wait for a new build.", "They agreed on it.", "–", ""] {
            assert_eq!(find(cut, other, 5), None, "{other}");
        }
        assert_eq!(
            find("They all agreed on it. We", whole, 5),
            None,
            "one word"
        );
    }

    #[test]
    fn the_rest_starts_after_the_known_words() {
        let known = words("Send it to weeks ahead.");
        for (text, rest) in [
            ("Send it, to weeks – ahead! Second", "Second"),
            ("Send it two weeks ahead. Second", "Second"),
            ("Send it to two weeks ahead. Second", "Second"),
            ("Send it to weeks ahead.", ""),
            ("Send it", ""),
            ("Send it to weeks before. Second one", "Second one"),
        ] {
            assert_eq!(after(text, &known), rest, "{text}");
        }
        assert_eq!(after("One two", &[]), "One two");
        let twice = words("so we go so we go");
        assert_eq!(after("so we go so we go so we go", &twice), "so we go");
        let known = words("one two three four five six we go");
        let far_too_early = "one two we go three four five six rest";
        assert_eq!(after(far_too_early, &known), "rest");
    }
}
