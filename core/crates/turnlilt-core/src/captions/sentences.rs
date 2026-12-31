//! Cuts what someone says into caption lines: a sentence each, or a few very short ones.

use std::ops::Range;

/// A shorter sentence joins the next one, because nobody can read it before it is gone.
const FEWEST_WORDS: usize = 4;

/// How many words more or fewer the finished lines can have in a newer text.
const DRIFT: usize = 3;

/// Written with a full stop at the end, and usually not the end of a sentence.
const ABBREVIATIONS: [&str; 16] = [
    "e.g", "i.e", "mr", "mrs", "ms", "dr", "prof", "st", "vs", "approx", "inc", "ltd", "jr", "sr",
    "fig", "dept",
];

/// The lines of a text, in order. Only the last one can be without its end.
pub fn split(text: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut rest = text.trim();
    let mut from = 0;
    while let Some(end) = sentence_end(rest, from) {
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

/// Where the first sentence after `from` ends.
fn sentence_end(text: &str, from: usize) -> Option<usize> {
    let mut words = from;
    for word in text[from..].split_whitespace() {
        // Both are parts of the same text.
        let start = words + text[words..].find(word)?;
        words = start + word.len();
        let bare = word.trim_end_matches(['"', '”', '’', '\'', ')']);
        let ends = match bare.chars().next_back() {
            Some('?' | '!') => true,
            Some('.' | '…') => {
                let next = text[words..].trim_start().chars().next();
                !is_abbreviation(bare) && !next.is_some_and(char::is_lowercase)
            }
            _ => false,
        };
        if ends {
            return Some(words);
        }
    }
    None
}

/// Also an initial, as in "J. Smith". A single digit can end a sentence.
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

/// The same with the byte where each one begins.
fn places(text: &str) -> impl Iterator<Item = (usize, String)> {
    let mut from = 0;
    let words = text.split_whitespace().filter_map(move |word| {
        // Both are parts of the same text.
        let start = from + text[from..].find(word)?;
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

/// Where a line is in the final text of its segment: one or more whole sentences with its words.
/// `before` is how many words came before the line, for words that were said twice. `None` when the
/// final text has other words, or has them inside of a longer sentence, which can mean the opposite.
pub fn find(text: &str, line: &str, before: usize) -> Option<Range<usize>> {
    let line = words(line);
    if line.is_empty() {
        return None;
    }
    let mut from = 0;
    let mut spoken = Vec::new();
    // The bytes of each sentence, and how many words come before its end.
    let mut ends = Vec::new();
    for piece in split(text) {
        // Both are parts of the same text.
        let start = from + text[from..].find(piece)?;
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
        let is_cut = is_last && distance <= DRIFT && is_same(&line, &spoken[first..], true);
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
        // The same words can be said twice. Those near the count are meant.
        let is_place = distance <= DRIFT && read.ends_with(last);
        let cost = distance + if is_place { 0 } else { DRIFT + 1 };
        if cost < best.0 {
            best = (cost, rest);
        }
        if rest.is_empty() || read.len() > known.len() + DRIFT {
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
        // Signs and case can differ, and words can be said twice.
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
        // A short sentence that is whole needs no more words.
        let short = "I agree with all of it. Yes, okay.";
        assert_eq!(find(short, "Yes okay.", 6), Some(24..short.len()));
        // Inside of a longer sentence they can mean the opposite.
        let text = "I don't think that is right for us. We agree on it.";
        for line in [
            "That is right for us.",
            "I don't think",
            "right for us. We agree on it.",
        ] {
            assert_eq!(find(text, line, 3), None, "{line}");
        }
        // The segment ended inside of the last one.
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
    }
}
