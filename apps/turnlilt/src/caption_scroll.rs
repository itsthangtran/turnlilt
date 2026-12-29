//! Which sentences of the meeting are on the screen while the user reads back, and where. Nothing
//! here draws or measures. The panel tells how high each sentence is.
//!
//! The position hangs on the topmost sentence that the user can see, not on a distance from the start
//! or the end. So that one stays where it is, whatever comes or grows above and below it. Only the
//! sentences near the screen are ever measured.

use std::sync::Arc;

use turnlilt_core::captions::{Caption, CaptionId};

/// The space below each sentence, which is part of its height.
pub const GAP: f64 = 16.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Scroll {
    anchor: CaptionId,
    /// Where the anchor was in the list last.
    index: usize,
    /// From the top of the view to the top of the anchor.
    top: f64,
    /// So many sentences were there when the user began to read back, or have been on the screen since.
    seen: usize,
    last_seen: CaptionId,
}

/// The height of a sentence, with the space below it.
pub trait Heights: FnMut(usize) -> f64 {}
impl<T: FnMut(usize) -> f64> Heights for T {}

impl Scroll {
    /// The last sentences, with the end at the bottom of the view. `None` if there are none.
    pub fn at_end(
        sentences: &[Arc<Caption>],
        room: f64,
        heights: &mut impl Heights,
    ) -> Option<Self> {
        let index = sentences.len().checked_sub(1)?;
        let mut scroll = Self {
            anchor: sentences[index].id,
            index,
            top: room - heights(index),
            seen: sentences.len(),
            last_seen: sentences[index].id,
        };
        scroll.scroll(sentences, 0.0, room, heights);
        Some(scroll)
    }

    /// Finds the anchor again after sentences came, went or changed. Tells whether it is now the end of
    /// a longer one that starts above it. Then [`Self::shift`] keeps what is below it where it is.
    pub fn follow(&mut self, sentences: &[Arc<Caption>]) -> Option<usize> {
        let last = sentences.len().checked_sub(1)?;
        let seen = (sentences.iter()).rposition(|it| has(it, self.last_seen));
        self.seen = seen.map_or(self.seen.min(last + 1), |index| index + 1);
        let is_same = |it: &Arc<Caption>| it.id == self.anchor;
        if sentences.get(self.index).is_some_and(is_same) {
            return None;
        }
        // The oldest ones went, or this one has other words now and its place is the same.
        let index = sentences.iter().rposition(|it| has(it, self.anchor));
        let is_joined = index.is_some_and(|index| !is_same(&sentences[index]));
        self.index = index.unwrap_or(self.index).min(last);
        self.anchor = sentences[self.index].id;
        is_joined.then_some(self.index)
    }

    pub const fn anchor(&self) -> CaptionId {
        self.anchor
    }

    /// Moves the start of the anchor, which has another height now.
    pub fn shift(&mut self, by: f64) {
        self.top += by;
    }

    /// Moves the sentences down by `by`, or up if that is negative, within a view that is `room`
    /// high. Returns whether the end is on the screen.
    pub fn scroll(
        &mut self,
        sentences: &[Arc<Caption>],
        by: f64,
        room: f64,
        heights: &mut impl Heights,
    ) -> bool {
        self.top += by;
        let bottom = self.find_first(sentences.len(), room, heights);
        if bottom < room {
            // Nothing is below the last sentence, unless all of them fit.
            self.top += room - bottom;
            self.find_first(sentences.len(), room, heights);
        }
        // Of the first one only the space below it can be left.
        let bottom_of_first = self.top + heights(self.index);
        if bottom_of_first <= GAP && self.index + 1 < sentences.len() {
            self.top = bottom_of_first;
            self.index += 1;
        }
        self.anchor = sentences[self.index].id;
        self.rows(sentences, room, heights);
        bottom <= room + 0.5
    }

    /// Follows an upper edge of the view that moved by `down`. The sentences stay on the display where
    /// they are.
    pub fn move_edge(&mut self, sentences: &[Arc<Caption>], down: f64, heights: &mut impl Heights) {
        self.top -= down;
        while self.top > 0.0 && self.index > 0 {
            self.index -= 1;
            self.top -= heights(self.index);
        }
        while self.index + 1 < sentences.len() {
            let bottom = self.top + heights(self.index);
            if bottom > GAP {
                break;
            }
            self.top = bottom;
            self.index += 1;
        }
        self.anchor = sentences[self.index].id;
    }

    /// Goes to the first sentence on the screen. Returns where the last sentence ends, or somewhere
    /// below the screen.
    fn find_first(&mut self, count: usize, room: f64, heights: &mut impl Heights) -> f64 {
        while self.top > 0.0 && self.index > 0 {
            self.index -= 1;
            self.top -= heights(self.index);
        }
        if self.index == 0 {
            self.top = self.top.min(0.0);
        }
        while self.index + 1 < count {
            let bottom = self.top + heights(self.index);
            if bottom > 0.0 {
                break;
            }
            self.top = bottom;
            self.index += 1;
        }
        let mut bottom = self.top;
        for index in self.index..count {
            bottom += heights(index);
            if bottom > room + 0.5 {
                break;
            }
        }
        bottom
    }

    /// The sentences on the screen, from the top, and where each of them starts.
    pub fn rows(
        &mut self,
        sentences: &[Arc<Caption>],
        room: f64,
        heights: &mut impl Heights,
    ) -> Vec<(usize, f64)> {
        let (mut index, mut y) = (self.index, self.top);
        while y > 0.0 && index > 0 {
            index -= 1;
            y -= heights(index);
        }
        let mut rows = Vec::new();
        while index < sentences.len() && y < room {
            let bottom = y + heights(index);
            if bottom > 0.0 {
                rows.push((index, y));
            }
            y = bottom;
            index += 1;
        }
        if index > self.seen {
            self.seen = index;
            self.last_seen = sentences[index - 1].id;
        }
        rows
    }

    /// The sentences that came since the user reads back and were never on the screen.
    pub const fn unseen(&self, count: usize) -> usize {
        count.saturating_sub(self.seen)
    }
}

/// Whether this is the sentence with that number, or it is a part of it.
fn has(sentence: &Caption, id: CaptionId) -> bool {
    sentence.id == id || sentence.joined.contains(&id)
}

/// The height of all sentences together, but not more than `most`.
pub fn total(count: usize, most: f64, heights: &mut impl Heights) -> f64 {
    let mut total = 0.0;
    for index in (0..count).rev() {
        total += heights(index);
        if total >= most {
            return most;
        }
    }
    total
}

/// "Back to now · 2 new sentences".
pub fn back_title(unseen: usize) -> String {
    match unseen {
        0 => "Back to now".to_owned(),
        1 => "Back to now · 1 new sentence".to_owned(),
        _ => format!("Back to now · {unseen} new sentences"),
    }
}

#[cfg(test)]
mod tests {
    use turnlilt_core::captions::Vietnamese;
    use turnlilt_core::transcript::SegmentId;

    use super::*;

    const ROOM: f64 = 100.0;

    fn sentences(ids: std::ops::Range<u64>) -> Vec<Arc<Caption>> {
        let caption = |id| {
            Arc::new(Caption {
                id: CaptionId {
                    segment: SegmentId(id),
                    sentence: 0,
                },
                joined: Vec::new(),
                english: "One.".into(),
                vietnamese: Vietnamese::Awaited,
            })
        };
        ids.map(caption).collect()
    }

    #[test]
    fn it_scrolls_to_the_start_and_back_to_the_end() {
        let all = sentences(0..10);
        let mut heights = |_| 40.0;
        let mut scroll = Scroll::at_end(&all, ROOM, &mut heights).unwrap();
        let end = [(7, -20.0), (8, 20.0), (9, 60.0)];
        assert_eq!(scroll.rows(&all, ROOM, &mut heights), end);
        assert!(!scroll.scroll(&all, 30.0, ROOM, &mut heights));
        let rows = scroll.rows(&all, ROOM, &mut heights);
        assert_eq!(rows, [(6, -30.0), (7, 10.0), (8, 50.0), (9, 90.0)]);
        assert!(!scroll.scroll(&all, 5000.0, ROOM, &mut heights));
        let start = [(0, 0.0), (1, 40.0), (2, 80.0)];
        assert_eq!(scroll.rows(&all, ROOM, &mut heights), start);
        assert!(!scroll.scroll(&all, -299.0, ROOM, &mut heights));
        assert!(scroll.scroll(&all, -1.0, ROOM, &mut heights));
        assert!(scroll.scroll(&all, -5000.0, ROOM, &mut heights));
        assert_eq!(scroll.rows(&all, ROOM, &mut heights), end);
    }

    #[test]
    fn nothing_on_the_screen_moves_while_the_meeting_goes_on() {
        let mut all = sentences(0..10);
        let mut heights = |_| 40.0;
        let mut scroll = Scroll::at_end(&all, ROOM, &mut heights).unwrap();
        scroll.scroll(&all, 130.0, ROOM, &mut heights);
        let rows = scroll.rows(&all, ROOM, &mut heights);
        assert_eq!(rows, [(4, -10.0), (5, 30.0), (6, 70.0)]);
        // Two new ones, and one above gets higher.
        all.extend(sentences(10..12));
        scroll.follow(&all);
        let mut heights = |index| if index < 4 { 55.0 } else { 40.0 };
        let rows = scroll.rows(&all, ROOM, &mut heights);
        assert_eq!(rows, [(4, -10.0), (5, 30.0), (6, 70.0)]);
        // The topmost one itself gets higher and moves only what is below it.
        let mut heights = |index| if index == 4 { 60.0 } else { 40.0 };
        let rows = scroll.rows(&all, ROOM, &mut heights);
        assert_eq!(rows, [(4, -10.0), (5, 50.0), (6, 90.0)]);
        assert_eq!(scroll.unseen(12), 2);
        // The oldest ones went.
        let left = &all[3..];
        scroll.follow(left);
        let mut heights = |_| 40.0;
        let rows = scroll.rows(left, ROOM, &mut heights);
        assert_eq!(rows, [(1, -10.0), (2, 30.0), (3, 70.0)]);
        assert_eq!(scroll.unseen(9), 2);
        // Scrolling down to one of the new ones.
        scroll.scroll(left, -170.0, ROOM, &mut heights);
        assert_eq!(scroll.unseen(9), 1);
    }

    /// The reader sees nothing of the first one any more, so the second one is the one that stays.
    #[test]
    fn a_sentence_that_just_left_moves_nothing_when_it_grows() {
        let all = sentences(0..10);
        let mut heights = |_| 40.0;
        let mut scroll = Scroll::at_end(&all, ROOM, &mut heights).unwrap();
        scroll.scroll(&all, 110.0, ROOM, &mut heights);
        let rows = scroll.rows(&all, ROOM, &mut heights);
        assert_eq!(rows, [(4, -30.0), (5, 10.0), (6, 50.0), (7, 90.0)]);
        let mut heights = |index| if index == 4 { 70.0 } else { 40.0 };
        let rows = scroll.rows(&all, ROOM, &mut heights);
        assert_eq!(rows, [(4, -60.0), (5, 10.0), (6, 50.0), (7, 90.0)]);
    }

    #[test]
    fn the_upper_edge_moves_without_the_sentences() {
        let all = sentences(0..10);
        let mut heights = |_| 40.0;
        let mut scroll = Scroll::at_end(&all, ROOM, &mut heights).unwrap();
        scroll.scroll(&all, 110.0, ROOM, &mut heights);
        let before = scroll.rows(&all, ROOM, &mut heights);
        scroll.move_edge(&all, 36.0, &mut heights);
        let rows = scroll.rows(&all, ROOM - 36.0, &mut heights);
        assert_eq!(rows, [(5, -26.0), (6, 14.0), (7, 54.0)]);
        scroll.move_edge(&all, -36.0, &mut heights);
        assert_eq!(scroll.rows(&all, ROOM, &mut heights), before);
    }

    #[test]
    fn a_corrected_sentence_keeps_its_place() {
        let mut all = sentences(0..3);
        let mut heights = |_| 80.0;
        let mut scroll = Scroll::at_end(&all, ROOM, &mut heights).unwrap();
        let rows = scroll.rows(&all, ROOM, &mut heights);
        all[2] = Arc::clone(&sentences(7..8)[0]);
        scroll.follow(&all);
        assert_eq!(scroll.rows(&all, ROOM, &mut heights), rows);
        scroll.follow(&all[..1]);
        assert_eq!(scroll.rows(&all[..1], ROOM, &mut heights)[0].0, 0);
    }

    /// Sentence 5 is the end of 4 now, and 7 the end of 6.
    #[test]
    fn a_sentence_that_joins_the_one_above_moves_nothing_below_it() {
        let mut all = sentences(0..10);
        let mut heights = |_| 40.0;
        let mut scroll = Scroll::at_end(&all, ROOM, &mut heights).unwrap();
        scroll.scroll(&all, 90.0, ROOM, &mut heights);
        assert_eq!(
            scroll.rows(&all, ROOM, &mut heights)[..2],
            [(5, -10.0), (6, 30.0)]
        );
        for index in [6, 4] {
            let end = all.remove(index + 1).id;
            Arc::make_mut(&mut all[index]).joined.push(end);
        }
        assert_eq!(scroll.follow(&all), Some(4));
        let mut heights = |index| if index == 4 || index == 5 { 70.0 } else { 40.0 };
        scroll.shift(40.0 - heights(4));
        assert_eq!(
            scroll.rows(&all, ROOM, &mut heights),
            [(4, -40.0), (5, 30.0)]
        );
        all.extend(sentences(10..11));
        assert_eq!(scroll.follow(&all), None);
        assert_eq!(scroll.unseen(all.len()), 1);
    }

    #[test]
    fn a_few_sentences_start_at_the_top() {
        let all = sentences(0..2);
        let mut heights = |_| 30.0;
        assert_eq!(total(2, ROOM, &mut heights), 60.0);
        assert_eq!(total(9, ROOM, &mut heights), ROOM);
        let mut scroll = Scroll::at_end(&all, ROOM, &mut heights).unwrap();
        for by in [0.0, 50.0, -50.0] {
            assert!(scroll.scroll(&all, by, ROOM, &mut heights));
            let rows = scroll.rows(&all, ROOM, &mut heights);
            assert_eq!(rows, [(0, 0.0), (1, 30.0)]);
        }
        assert_eq!(Scroll::at_end(&[], ROOM, &mut heights), None);
    }

    /// A sentence that is higher than the view can be read to its end.
    #[test]
    fn a_very_long_sentence_scrolls_through() {
        let all = sentences(0..2);
        let mut heights = |index| [30.0, 250.0][index];
        let mut scroll = Scroll::at_end(&all, ROOM, &mut heights).unwrap();
        assert_eq!(scroll.rows(&all, ROOM, &mut heights), [(1, -150.0)]);
        scroll.scroll(&all, 100.0, ROOM, &mut heights);
        assert_eq!(scroll.rows(&all, ROOM, &mut heights), [(1, -50.0)]);
        scroll.scroll(&all, 60.0, ROOM, &mut heights);
        assert_eq!(
            scroll.rows(&all, ROOM, &mut heights),
            [(0, -20.0), (1, 10.0)]
        );
    }

    #[test]
    fn the_button_counts_in_plain_words() {
        let titles = [0, 1, 2].map(back_title);
        let expected = [
            "Back to now",
            "Back to now · 1 new sentence",
            "Back to now · 2 new sentences",
        ];
        assert_eq!(titles, expected);
    }
}
