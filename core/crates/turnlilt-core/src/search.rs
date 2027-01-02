use std::ops::Range;

use crate::captions::bare;
use crate::notes::{Cuts, Found, FoundLine, SessionId, Translated};
use crate::transcript::Segment;

pub(crate) struct Spoken {
    pub(crate) session: SessionId,
    pub(crate) segments: Vec<Segment>,
    pub(crate) translations: Vec<Translated>,
}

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
        let bit_of = |index: usize| 1_u64 << index.min(63);
        let mut words_in = |text: &str| {
            folded.clear();
            fold(text, &mut folded);
            let words = self.0.iter().enumerate();
            let there = words.filter(|(_, word)| find_word_start(&folded, word, 0).is_some());
            there.fold(0, |all, (index, _)| all | bit_of(index))
        };
        let every = u64::MAX >> (64 - self.0.len().min(64));
        'note: for spoken in sessions {
            let cuts = Cuts::new(&spoken.segments, &spoken.translations);
            let own: Vec<_> = (spoken.segments.iter())
                .map(|segment| words_in(segment.text.as_str()))
                .collect();
            let mut with_translations = own.clone();
            for (parts, vietnamese) in cuts.translated() {
                let first = parts.start;
                let later = own[parts].iter().fold(0, |all, words| all | words);
                with_translations[first] |= later | words_in(vietnamese.as_str());
            }
            let wanted = with_translations.iter().enumerate();
            let wanted = wanted.filter(|(_, words)| **words == every);
            let wanted = wanted.map(|(index, _)| index);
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

    fn marks<const N: usize>(&self, texts: [&str; N]) -> Option<[Vec<Range<usize>>; N]> {
        let texts = texts.map(Folded::new);
        let mut marks = [const { Vec::new() }; N];
        for word in &self.0 {
            let mut is_there = false;
            for (text, marks) in texts.iter().zip(&mut marks) {
                let mut from = 0;
                while let Some(start) = find_word_start(&text.folded, word, from) {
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

struct Folded {
    folded: String,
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

fn find_word_start(folded: &str, word: &str, mut from: usize) -> Option<usize> {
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
    let start = folded.len();
    let mut rest = text;
    while let Some(at) = rest.bytes().position(|byte| !byte.is_ascii()) {
        folded.push_str(&rest[..at]);
        let mut letters = rest[at..].chars();
        if let Some(letter) = letters.next().and_then(base) {
            folded.push(letter);
        }
        rest = letters.as_str();
    }
    folded.push_str(rest);
    folded[start..].make_ascii_lowercase();
}

fn base(letter: char) -> Option<char> {
    if letter.is_ascii() {
        return Some(letter.to_ascii_lowercase());
    }
    Some(match letter {
        '\u{300}'..='\u{36f}' => return None,
        '’' => '\'',
        'À'..='Å' | 'à'..='å' | 'Ā'..='ą' | 'Ǎ' | 'ǎ' | 'Ạ'..='ặ' => 'a',
        'Ç' | 'ç' | 'Ć'..='č' => 'c',
        'Ď'..='đ' => 'd',
        'È'..='Ë' | 'è'..='ë' | 'Ē'..='ě' | 'Ẹ'..='ệ' => 'e',
        'Ĝ'..='ģ' => 'g',
        'Ì'..='Ï' | 'ì'..='ï' | 'Ĩ'..='İ' | 'Ỉ'..='ị' => 'i',
        'Ĺ'..='ł' => 'l',
        'Ñ' | 'ñ' | 'Ń'..='ň' => 'n',
        'Ò'..='Ö' | 'Ø' | 'ò'..='ö' | 'ø' | 'Ō'..='ő' | 'Ơ' | 'ơ' | 'Ọ'..='ợ' => 'o',
        'Ŕ'..='ř' => 'r',
        'Ś'..='š' | 'Ș' | 'ș' => 's',
        'Ţ'..='ť' | 'Ț' | 'ț' => 't',
        'Ù'..='Ü' | 'ù'..='ü' | 'Ũ'..='ų' | 'Ư' | 'ư' | 'Ụ'..='ự' => 'u',
        'Ý' | 'ý' | 'ÿ' | 'Ŷ'..='Ÿ' | 'Ỳ'..='ỹ' => 'y',
        'Ź'..='ž' => 'z',
        other => other.to_lowercase().next().unwrap_or(other),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::{NoteId, Source};
    use crate::transcript::SegmentId;

    fn marked(query: &str, text: &str) -> Vec<String> {
        let marks = Query::new(query).unwrap().marks([text]);
        let [marks] = marks.unwrap_or_default();
        marks.into_iter().map(|it| text[it].to_owned()).collect()
    }

    #[test]
    fn case_and_accents_do_not_matter_in_the_query_or_the_text() {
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
                assert_eq!(marked(&upper, plain), [plain]);
                assert_eq!(marked(plain, &upper), [upper]);
            }
        }
        let decomposed = "D\u{61}\u{302}\u{301}u va\u{300} đích";
        assert_eq!(marked("dấu", decomposed), ["D\u{61}\u{302}\u{301}u"]);
        assert_eq!(marked("va", decomposed), ["va\u{300}"]);
        assert_eq!(marked("Dich", decomposed), ["đích"]);
    }

    #[test]
    fn a_word_is_found_from_its_beginning() {
        let text = "Triển khai rollout của orders-v2: 50% (hôm nay), can’t đợi";
        assert_eq!(marked("roll", text), ["roll"]);
        assert!(marked("out", text).is_empty());
        assert_eq!(marked("v2", text), ["v2"]);
        assert_eq!(marked("orders-v2", text), ["orders-v2"]);
        assert_eq!(marked("“hom” can't", text), ["hôm", "can’t"]);
        assert_eq!(marked("khai r rollout", text), ["khai", "rollout"]);
        assert!(marked("khai budget", text).is_empty());
        assert!(Query::new(" … , ").is_none());
    }

    #[test]
    fn a_query_can_have_more_words_than_the_mask_has_bits() {
        let words: Vec<_> = (100..170).map(|word| word.to_string()).collect();
        let spoken = |text: String| Spoken {
            session: SessionId([0; 16]),
            segments: vec![Segment {
                id: SegmentId(1),
                source: Source::Microphone,
                revision: 1,
                start_frame: 0,
                end_frame: 1,
                start_ns: 0,
                end_ns: 1,
                text: text.into(),
                language: None,
                is_final: true,
                at_pause: false,
            }],
            translations: Vec::new(),
        };
        let note = || Found {
            note: NoteId([0; 16]),
            title: "".into(),
            created_at: 0,
            project: None,
            title_matches: Vec::new(),
            lines: Vec::new(),
            has_more: false,
        };
        let query = Query::new(&words.join(" ")).unwrap();
        let all = query.look_in(note(), &[spoken(words.join(" "))], 5);
        assert_eq!(all.unwrap().lines.len(), 1);
        let one_less = spoken(words[1..].join(" "));
        assert_eq!(query.look_in(note(), &[one_less], 5), None);
    }
}
