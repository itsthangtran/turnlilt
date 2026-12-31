//! Finds words in titles and sentences without regard to case and accents.
//!
//! There is no index. The stored words of a hundred hours are a few megabytes, and reading them
//! takes less time than a keystroke, so nothing can get out of step or be left after a deletion.

use std::ops::Range;

use crate::captions::bare;
use crate::notes::{Cuts, Found, FoundLine, SessionId, Translated};
use crate::transcript::Segment;

/// The words of one stored session.
pub(crate) struct Spoken {
    pub(crate) session: SessionId,
    pub(crate) segments: Vec<Segment>,
    pub(crate) translations: Vec<Translated>,
}

/// What to look for, one word at least. Without `Debug`, because it is private.
pub(crate) struct Query(Vec<String>);

impl Query {
    pub(crate) fn new(text: &str) -> Option<Self> {
        let mut words: Vec<_> = text
            .split_whitespace()
            .map(|word| {
                let mut folded = String::new();
                fold(bare(word), &mut folded);
                folded
            })
            .filter(|word| !word.is_empty())
            .collect();
        words.sort_unstable();
        words.dedup();
        (!words.is_empty()).then_some(Self(words))
    }

    /// Completes `note` with what it has. `None` when that is nothing.
    pub(crate) fn look_in(
        &self,
        mut note: Found,
        sessions: &[Spoken],
        most_lines: usize,
    ) -> Option<Found> {
        if let Some([title]) = self.marks([note.title.as_str()]) {
            note.title_matches = title;
        }
        let mut folded = String::new();
        let mut has_any = |text: &str| {
            folded.clear();
            fold(text, &mut folded);
            self.0.iter().any(|word| find(&folded, word, 0).is_some())
        };
        'note: for spoken in sessions {
            let cuts = Cuts::new(&spoken.segments, &spoken.translations);
            // Only a few segments have one of the words, and only those are cut into sentences.
            let mut wanted: Vec<bool> = (spoken.segments.iter())
                .map(|segment| has_any(segment.text.as_str()))
                .collect();
            for (parts, vietnamese) in cuts.translated() {
                if parts.clone().any(|part| wanted[part]) || has_any(vietnamese.as_str()) {
                    wanted[parts.start] = true;
                }
            }
            let wanted = (0..wanted.len()).filter(|index| wanted[*index]);
            for sentence in wanted.flat_map(|index| cuts.sentences(index)) {
                let vietnamese = sentence.vietnamese.as_ref().map_or("", |it| it.as_str());
                let texts = [sentence.english.as_str(), vietnamese];
                let Some([english, vietnamese]) = self.marks(texts) else {
                    continue;
                };
                if note.lines.len() == most_lines {
                    note.has_more = true;
                    break 'note;
                }
                note.lines.push(FoundLine {
                    session: spoken.session,
                    sentence,
                    english,
                    vietnamese,
                });
            }
        }
        let has_found = !note.title_matches.is_empty() || !note.lines.is_empty() || note.has_more;
        has_found.then_some(note)
    }

    /// Where the words are in each text. `None` when a word is in none of them.
    fn marks<const N: usize>(&self, texts: [&str; N]) -> Option<[Vec<Range<usize>>; N]> {
        let texts = texts.map(Folded::new);
        let mut marks = [const { Vec::new() }; N];
        for word in &self.0 {
            let mut is_there = false;
            for (text, marks) in texts.iter().zip(&mut marks) {
                let mut from = 0;
                while let Some(start) = find(&text.folded, word, from) {
                    from = start + word.len();
                    marks.push(text.origin[start]..text.origin[from]);
                    is_there = true;
                }
            }
            if !is_there {
                return None;
            }
        }
        for marks in &mut marks {
            marks.sort_unstable_by_key(|mark: &Range<usize>| (mark.start, mark.end));
            // "roll" and "rollout" mark one word once.
            marks.dedup_by(|next, last| {
                let is_joined = next.start < last.end;
                if is_joined {
                    last.end = last.end.max(next.end);
                }
                is_joined
            });
        }
        Some(marks)
    }
}

/// A text without case and accents that knows where each of its bytes came from.
struct Folded {
    folded: String,
    /// For each byte, and for the end.
    origin: Vec<usize>,
}

impl Folded {
    fn new(text: &str) -> Self {
        let mut folded = String::with_capacity(text.len());
        let mut origin = Vec::with_capacity(text.len() + 1);
        for (at, letter) in text.char_indices() {
            folded.extend(base(letter));
            origin.resize(folded.len(), at);
        }
        origin.push(text.len());
        Self { folded, origin }
    }
}

/// The first place from `from` on where a word of the folded text begins with `word`.
fn find(folded: &str, word: &str, mut from: usize) -> Option<usize> {
    let has_letter = word.starts_with(char::is_alphanumeric);
    while let Some(at) = folded[from..].find(word) {
        let start = from + at;
        if !has_letter || !folded[..start].ends_with(char::is_alphanumeric) {
            return Some(start);
        }
        from = start + word.chars().next().map_or(1, char::len_utf8);
    }
    None
}

fn fold(text: &str, folded: &mut String) {
    for letter in text.chars() {
        folded.extend(base(letter));
    }
}

/// The letter in lower case without its accents. None for an accent that is a character of its own.
fn base(letter: char) -> Option<char> {
    if letter.is_ascii() {
        return Some(letter.to_ascii_lowercase());
    }
    let lower = letter.to_lowercase().next().unwrap_or(letter);
    Some(match lower {
        '\u{300}'..='\u{36f}' => return None,
        '’' => '\'',
        'à'..='å' | 'ā' | 'ă' | 'ą' | 'ǎ' | 'ạ'..='ặ' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' | 'ẹ'..='ệ' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ỉ'..='ị' => 'i',
        'ĺ' | 'ļ' | 'ľ' | 'ł' => 'l',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' | 'ơ' | 'ọ'..='ợ' => 'o',
        'ŕ' | 'ŗ' | 'ř' => 'r',
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => 's',
        'ţ' | 'ť' | 'ț' => 't',
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' | 'ư' | 'ụ'..='ự' => 'u',
        'ý' | 'ÿ' | 'ŷ' | 'ỳ'..='ỹ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(query: &str, text: &str) -> Vec<String> {
        let marks = Query::new(query).unwrap().marks([text]);
        let [marks] = marks.unwrap_or_default();
        marks.into_iter().map(|it| text[it].to_owned()).collect()
    }

    #[test]
    fn case_and_accents_do_not_matter_in_the_query_or_the_text() {
        // Every Vietnamese letter with every tone, and with none.
        for (plain, letters) in [
            ("a", "aàảãáạăằẳẵắặâầẩẫấậ"),
            ("d", "dđ"),
            ("e", "eèẻẽéẹêềểễếệ"),
            ("i", "iìỉĩíị"),
            ("o", "oòỏõóọôồổỗốộơờởỡớợ"),
            ("u", "uùủũúụưừửữứự"),
            ("y", "yỳỷỹýỵ"),
        ] {
            for letter in letters.chars() {
                let upper: String = letter.to_uppercase().collect();
                assert_eq!(marked(plain, &upper), [upper.clone()]);
                assert_eq!(marked(&upper, plain), [plain]);
            }
        }
        // The same letters as a base with accents of their own, as macOS writes them in file names.
        let apart = "D\u{61}\u{302}\u{301}u va\u{300} đích";
        assert_eq!(marked("dấu", apart), ["D\u{61}\u{302}\u{301}u"]);
        assert_eq!(marked("va", apart), ["va\u{300}"]);
        assert_eq!(marked("Dich", apart), ["đích"]);
    }

    #[test]
    fn a_word_is_found_from_its_beginning() {
        let text = "Triển khai rollout của orders-v2: 50% (hôm nay), can’t đợi";
        assert_eq!(marked("roll", text), ["roll"]);
        assert!(marked("out", text).is_empty());
        assert_eq!(marked("v2", text), ["v2"]);
        assert_eq!(marked("orders-v2", text), ["orders-v2"]);
        assert_eq!(marked("“hom” can't", text), ["hôm", "can’t"]);
        // All of them, in any order, and one that contains another is marked once.
        assert_eq!(marked("khai r rollout", text), ["khai", "rollout"]);
        assert!(marked("khai budget", text).is_empty());
        assert!(Query::new(" … , ").is_none());
    }
}
