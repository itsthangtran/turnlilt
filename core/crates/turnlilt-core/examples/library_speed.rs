//! How long the library takes with 200 made-up meetings of 60 minutes: the list, the longest wait to
//! open a note, and searches that find nothing, little and almost everything.
//!
//! `cargo run --release -p turnlilt-core --example library_speed`

use std::error::Error;
use std::fmt::Write;
use std::time::{Duration, Instant};

use rusqlite::{Connection, params};
use turnlilt_core::{Core, DATABASE_FILE};

const MEETINGS: i64 = 200;
/// The sources take turns, 15 seconds each.
const SEGMENTS: i64 = 240;
const SENTENCES: usize = 4;
const ROUNDS: usize = 20;
const SECOND: i64 = 1_000_000_000;

const ENGLISH: [&str; 24] = [
    "the", "rollout", "we", "need", "budget", "for", "to", "service", "team", "review", "and",
    "deploy", "customer", "should", "on", "database", "next", "week", "because", "latency", "is",
    "higher", "than", "expected",
];
const VIETNAMESE: [&str; 24] = [
    "chúng", "ta", "cần", "triển", "khai", "dịch", "vụ", "ngân", "sách", "đội", "được", "khách",
    "hàng", "tuần", "tới", "vì", "độ", "trễ", "cao", "hơn", "dự", "kiến", "rollout", "và",
];

/// The same words in every run.
struct Dice(u64);

impl Dice {
    fn sentence(&mut self, words: &[&str], count: usize) -> String {
        let mut text = String::new();
        for _ in 0..count {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            let word = words[self.0 as usize % words.len()];
            let _ = write!(text, "{word} ");
        }
        text.pop();
        text.push('.');
        if let Some(first) = text.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        text
    }
}

fn fill(store: &mut Connection) -> rusqlite::Result<usize> {
    let mut dice = Dice(42);
    let mut bytes = 0;
    let tx = store.transaction()?;
    for meeting in 1..=MEETINGS {
        let id = format!("{meeting:032x}");
        let at = 1_700_000_000_000 + meeting * 7_200_000;
        tx.execute(
            "INSERT INTO notes (id, space_id, title, created_at)
             SELECT ?1, id, 'Weekly ' || ?2, ?3 FROM spaces",
            params![id, meeting, at],
        )?;
        tx.execute(
            "INSERT INTO sessions VALUES (?1, ?1, 1, 'start', 'saved', 'off', ?2, ?3, 'stopped')",
            params![id, at, at + 3_600_000],
        )?;
        for source in ["mic", "system"] {
            tx.execute(
                "INSERT INTO session_inputs VALUES
                     (?1, ?2, NULL, 48000, 172800000, 172800000, 'stopped', 172800000)",
                params![id, source],
            )?;
            let mut mark = tx.prepare_cached("INSERT INTO clock_marks VALUES (?1, ?2, ?3, ?4)")?;
            for second in 1..=3600 {
                mark.execute(params![id, source, second * 48_000, second * SECOND])?;
            }
        }
        for segment in 1..=SEGMENTS {
            let mut text = String::new();
            let mut ranges = Vec::new();
            for _ in 0..SENTENCES {
                let start = text.len();
                text.push_str(&dice.sentence(&ENGLISH, 10));
                ranges.push(start..text.len());
                text.push(' ');
            }
            text.pop();
            // One word that each meeting has once, and one that only the oldest has.
            if segment == SEGMENTS {
                text.push_str(if meeting == 1 {
                    " Once, zebra."
                } else {
                    " Once."
                });
            }
            let source = if segment % 2 == 0 { "system" } else { "mic" };
            let start = (segment - 1) * 15;
            tx.prepare_cached(
                "INSERT INTO segments VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6, ?7, ?8, 'en')",
            )?
            .execute(params![
                id,
                segment,
                source,
                start * 48_000,
                (start + 15) * 48_000,
                start * SECOND,
                (start + 15) * SECOND,
                text
            ])?;
            bytes += text.len();
            if source == "mic" {
                continue;
            }
            for range in ranges {
                let vietnamese = dice.sentence(&VIETNAMESE[1..], 14);
                bytes += vietnamese.len();
                tx.prepare_cached("INSERT INTO translations VALUES (?1, ?2, ?3, ?2, ?4, ?5)")?
                    .execute(params![
                        id,
                        segment,
                        range.start as i64,
                        range.end as i64,
                        vietnamese
                    ])?;
            }
        }
    }
    tx.commit()?;
    Ok(bytes)
}

/// Prints the first, the median and the longest time.
fn time<T>(what: &str, mut work: impl FnMut() -> T) -> T {
    let mut times = Vec::new();
    let mut last = None;
    for _ in 0..ROUNDS {
        let start = Instant::now();
        last = Some(work());
        times.push(start.elapsed());
    }
    let first = times[0];
    times.sort_unstable();
    let ms = |time: Duration| time.as_secs_f64() * 1000.0;
    println!(
        "{what:<28} first {:>6.1} ms, median {:>6.1} ms, longest {:>6.1} ms",
        ms(first),
        ms(times[ROUNDS / 2]),
        ms(times[ROUNDS - 1])
    );
    last.expect("at least one round")
}

fn main() -> Result<(), Box<dyn Error>> {
    let profile = tempfile::tempdir()?;
    drop(Core::open(profile.path())?);
    let mut store = Connection::open(profile.path().join(DATABASE_FILE))?;
    let bytes = fill(&mut store)?;
    drop(store);
    println!("{MEETINGS} meetings, {:.1} MB of words", bytes as f64 / 1e6);

    let core = Core::open(profile.path())?;
    let notes = time("list", || core.notes())?;
    let note = time("open one", || core.note(&notes[0].id))?;
    assert_eq!(note.sentences[0].len(), SEGMENTS as usize * SENTENCES + 1);
    for (what, words, count) in [
        ("search nothing", "giraffe", 0),
        ("search one", "zebra", 1),
        ("search one in each", "once", 200),
        ("search a common word", "trien khai", 200),
        ("search one letter", "t", 200),
        ("search words far apart", "zebra rollout khai", 0),
    ] {
        let found = time(what, || core.search(words, 5))?;
        assert_eq!(found.len(), count, "{words}");
    }
    Ok(())
}
