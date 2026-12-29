//! Whether a line goes on from the one before a pause, and how both read as one sentence.

/// What a line says about the one before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    /// It is the rest of the same sentence. None of 38 separate neighbors looked like that.
    Strong,
    /// It can be the rest or a sentence of its own. If the speaker made no pause before it, it was a
    /// sentence of its own in three of four places.
    Weak,
    None,
}

/// No sentence of a call began with them.
const STRONG: [&str; 4] = ["which", "who", "to", "except"];

/// Both a rest and a new sentence begin with them. Words such as "but", "for", "if" and "until" are not
/// here, because in recorded calls they began a new sentence more often.
const WEAK: [&str; 13] = [
    "and", "because", "that", "even", "as", "since", "so", "where", "with", "than", "although",
    "though", "while",
];

/// Other words that only a sentence start writes with a capital. Any other word can be a name.
const COMMON: [&str; 33] = [
    "but", "or", "when", "until", "if", "for", "then", "the", "a", "an", "it", "its", "we", "our",
    "he", "she", "they", "you", "this", "these", "there", "in", "on", "at", "by", "after",
    "before", "not", "are", "was", "from", "is", "delay",
];

/// The same in Vietnamese, for the words that a second part begins with.
const COMMON_VIETNAMESE: [&str; 30] = [
    "và", "nhưng", "vì", "nên", "hoặc", "hay", "khi", "nếu", "mặc", "dù", "để", "mà", "cho",
    "trong", "còn", "thì", "rồi", "do", "bởi", "với", "như", "từ", "trừ", "sau", "trước", "ngay",
    "thậm", "đến", "cả", "vậy",
];

const END: [char; 6] = ['.', ',', '?', '!', '…', ' '];

/// Whether the text ends as a sentence does.
pub fn has_end(text: &str) -> bool {
    without_quotes(text).ends_with(['.', '?', '!'])
}

fn without_quotes(text: &str) -> &str {
    text.trim_end_matches(['"', '”', '’', '\'', ')', ' '])
}

/// How `next` goes on from `line`.
pub fn sign(line: &str, next: &str) -> Sign {
    let line = without_quotes(line);
    // The engine also writes a comma where another sentence follows. In recorded meetings most lines
    // after one were not the rest.
    if line.ends_with(',') {
        return Sign::None;
    }
    let has_end = has_end(line);
    let first = first_word(next);
    let is_one_of = |words: &[&str]| words.iter().any(|it| it.eq_ignore_ascii_case(first));
    if !has_end || next.starts_with(char::is_lowercase) || is_one_of(&STRONG) {
        Sign::Strong
    } else if line.ends_with('.') && is_one_of(&WEAK) {
        Sign::Weak
    } else {
        Sign::None
    }
}

/// The first word, without what follows it, as in "Because," and "that's".
fn first_word(text: &str) -> &str {
    let end = text.find(|it: char| !it.is_alphanumeric());
    &text[..end.unwrap_or(text.len())]
}

/// Both parts as one English sentence.
pub fn english(line: &str, next: &str) -> String {
    let first = first_word(next);
    let lists = [&STRONG[..], &WEAK, &COMMON];
    let is_common = lists
        .concat()
        .iter()
        .any(|it| it.eq_ignore_ascii_case(first));
    join(line, next, is_common)
}

/// Both translations as one paragraph, without the full stop between them.
pub fn vietnamese(line: &str, next: &str) -> String {
    let first = first_word(next).to_lowercase();
    join(line, next, COMMON_VIETNAMESE.contains(&first.as_str()))
}

fn join(line: &str, next: &str, lowers: bool) -> String {
    let mut joined = line.trim_end_matches(END).to_owned();
    joined.push(' ');
    let mut letters = next.chars();
    if lowers && let Some(first) = letters.next() {
        joined.extend(first.to_lowercase());
    }
    joined.push_str(letters.as_str());
    joined
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_sure_rest_has_the_strong_sign() {
        for (line, next, expected) in [
            (
                "The new limit applies to every account.",
                "Except the old ones.",
                Sign::Strong,
            ),
            (
                "We need one more person.",
                "Who knows both systems.",
                Sign::Strong,
            ),
            (
                "I spoke with their manager.",
                "to confirm the date.",
                Sign::Strong,
            ),
            (
                "If the cache is cold,",
                "The first request takes long.",
                Sign::None,
            ),
            ("We asked the team,", "which has no time.", Sign::None),
            ("He said “ship it,”", "And he left.", Sign::None),
            ("I would move part of it", "Into the offsite.", Sign::Strong),
            (
                "The build is green again.",
                "And the notes are ready.",
                Sign::Weak,
            ),
            (
                "The dashboard shows an error.",
                "When the token is old.",
                Sign::None,
            ),
            ("He told me.", "That two vans broke.", Sign::Weak),
            ("Call them first.", "Until then we wait.", Sign::None),
            ("We keep the page.", "But nobody uses it.", Sign::None),
            (
                "We tested it on Android.",
                "Because, well, it was late.",
                Sign::Weak,
            ),
            ("Let us stop here.", "Android is next.", Sign::None),
            ("Shall we move it?", "Or do we wait?", Sign::None),
            ("That is all.", "Whichever you like.", Sign::None),
            ("He said “ship it.”", "And he left.", Sign::Weak),
        ] {
            assert_eq!(sign(line, next), expected, "{line} {next}");
        }
    }

    #[test]
    fn both_parts_read_as_one_sentence() {
        for (line, next, expected) in [
            (
                "If it is cold",
                "the first one waits.",
                "If it is cold the first one waits.",
            ),
            (
                "We need a person.",
                "Who knows both.",
                "We need a person who knows both.",
            ),
            (
                "I asked them and",
                "Minh said yes.",
                "I asked them and Minh said yes.",
            ),
            ("We wait until", "I have it.", "We wait until I have it."),
            ("We wait until", "It is done.", "We wait until it is done."),
        ] {
            assert_eq!(english(line, next), expected);
        }
        assert_eq!(
            vietnamese("Mình dời cuộc họp.", "Vì trễ quá."),
            "Mình dời cuộc họp vì trễ quá."
        );
        assert_eq!(
            vietnamese("Tôi hỏi rồi.", "Minh đồng ý."),
            "Tôi hỏi rồi Minh đồng ý."
        );
    }
}
