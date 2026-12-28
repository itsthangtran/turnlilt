//! Translates lines through the worker and the real helper, one after the other.
//!
//!     cargo run --release -p turnlilt-caption --example captions -- <helper> <model folder> <lines.tsv>
//!
//! Each line of the input is an ID, the line to translate and up to three earlier lines of the
//! others, separated by tabs. Each line of the output is the ID, the translation, the seconds from
//! the request to the answer and the seconds to its first words. Then it releases the model and waits for a line on standard input.

use std::error::Error;
use std::io::{self, BufRead};
use std::sync::mpsc;
use std::time::Instant;
use std::{env, fs};

use turnlilt_caption::{CaptionWorker, EngineProcess};
use turnlilt_core::caption::{LineId, Translate, TranslationEvent, TranslationRequest};
use turnlilt_core::session::{Generation, Source};
use turnlilt_core::transcript::SegmentId;

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = env::args_os().skip(1);
    let mut argument = || {
        arguments
            .next()
            .ok_or("usage: <helper> <model folder> <lines.tsv>")
    };
    let (helper, models, lines) = (argument()?, argument()?, argument()?);
    let pause = env::var_os("TURNLILT_REPLAY_PAUSE").is_some();
    let worker = CaptionWorker::new(EngineProcess::new(helper.into(), models.into()))?;
    let (sink, events) = mpsc::channel();
    let began = Instant::now();
    worker.prepare(Box::new(move |event| {
        let _ = sink.send(event);
    }));
    let first = events.recv()?;
    eprintln!("{first:?} after {:.2} s", began.elapsed().as_secs_f64());
    let wait = |what: &str| -> io::Result<()> {
        if pause {
            eprintln!("{what}: press Return");
            io::stdin().lock().read_line(&mut String::new())?;
        }
        Ok(())
    };
    wait("loaded")?;
    for (number, row) in fs::read_to_string(lines)?.lines().enumerate() {
        let mut fields = row.split('\t');
        let (Some(id), Some(text)) = (fields.next(), fields.next()) else {
            return Err("a row needs an ID and a line".into());
        };
        let began = Instant::now();
        worker.translate(TranslationRequest {
            line: LineId {
                generation: Generation(1),
                source: Source::SystemAudio,
                segment: SegmentId(number as u64 + 1),
                sentence: 0,
            },
            text: text.into(),
            context: fields
                .map(|line| (Source::SystemAudio, line.into()))
                .collect(),
        });
        let mut first = None;
        let mut shown = String::new();
        let answer = loop {
            match events.recv()? {
                TranslationEvent::Partial { text, .. } => {
                    first.get_or_insert_with(|| began.elapsed());
                    assert!(text.as_str().starts_with(&shown), "a caption lost words");
                    shown = text.as_str().to_owned();
                }
                TranslationEvent::Translated { text, .. } => break text.as_str().to_owned(),
                TranslationEvent::Failed { .. } => break String::from("<failed>"),
                other => eprintln!("{other:?}"),
            }
        };
        assert!(answer.starts_with(&shown), "a caption lost words");
        let took = began.elapsed();
        let first = first.unwrap_or(took).as_secs_f64();
        println!("{id}\t{answer}\t{:.3}\t{first:.3}", took.as_secs_f64());
    }
    wait("translated")?;
    worker.release();
    wait("released")?;
    Ok(())
}
