//! Plays recordings through the real worker and engine. Writes the lines that
//! `experiments/s03-asr/compare-engines.mjs` scores. Uses no audio device.
//!
//!     cargo build --release -p turnlilt-speech --bins
//!     cargo run --release -p turnlilt-speech --example replay -- <models> <jobs.tsv> <results.jsonl> [--live] [--crash]
//!
//! A line of the jobs file has an ID, a language (or `auto`) and a 16-bit mono WAV file. `--live`
//! plays the first two lines as both sources of one meeting, at the speed of the clock. `--crash`
//! kills the helper every five seconds.

mod wav;

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use std::{env, error, fs, process, thread};

use turnlilt_core::session::{Cutoff, Generation, Source};
use turnlilt_core::speech::{SPEECH_DEADLINE, Speech, SpeechEvent};
use turnlilt_speech::{EngineProcess, SpeechWorker};

struct Recording {
    id: String,
    language: Option<String>,
    rate: u32,
    samples: Vec<f32>,
}

impl Recording {
    /// Frames in 100 ms.
    fn batch(&self) -> usize {
        self.rate as usize / 10
    }

    fn seconds(&self, frame: u64) -> f64 {
        frame as f64 / f64::from(self.rate)
    }
}

fn read(line: &str) -> Result<Recording, Box<dyn error::Error>> {
    let mut fields = line.split('\t');
    let mut field = || fields.next().ok_or("a job needs three fields");
    let (id, language, file) = (field()?, field()?, field()?);
    let (rate, samples) = wav::read(file)?;
    Ok(Recording {
        id: id.to_owned(),
        language: (language != "auto").then(|| language.to_owned()),
        rate,
        samples,
    })
}

fn main() -> Result<(), Box<dyn error::Error>> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let [models, jobs, results, options @ ..] = arguments.as_slice() else {
        return Err("usage: replay <models> <jobs.tsv> <results.jsonl> [--live] [--crash]".into());
    };
    let live = options.iter().any(|option| option == "--live");
    // The example is one folder below the programs.
    let helper = env::current_exe()?.with_file_name("../turnlilt-speech-engine");
    if options.iter().any(|option| option == "--crash") {
        thread::spawn(|| {
            loop {
                thread::sleep(Duration::from_secs(5));
                let own = process::id().to_string();
                let mut kill = process::Command::new("pkill");
                let _ = kill.args(["-ABRT", "-P", &own]).status();
            }
        });
    }
    let recordings = fs::read_to_string(jobs)?
        .lines()
        .map(read)
        .collect::<Result<Vec<_>, _>>()?;
    let worker = SpeechWorker::new(EngineProcess::new(helper, PathBuf::from(models)))?;
    let meetings: Vec<&[Recording]> = if live {
        vec![&recordings[..2]]
    } else {
        recordings.chunks(1).collect()
    };
    let mut lines = String::new();
    for (meeting, number) in meetings.into_iter().zip(1..) {
        play(&worker, Generation(number), meeting, live, &mut lines);
    }
    fs::write(results, lines)?;
    Ok(())
}

fn play(
    worker: &SpeechWorker,
    generation: Generation,
    meeting: &[Recording],
    live: bool,
    lines: &mut String,
) {
    let sources: Vec<(Source, &Recording)> = Source::ALL.into_iter().zip(meeting).collect();
    let inputs: Vec<_> = sources
        .iter()
        .map(|(source, from)| (*source, from.rate))
        .collect();
    let (events, received) = mpsc::channel();
    let begin = Instant::now();
    let sink = Box::new(move |event| drop(events.send((begin.elapsed(), event))));
    worker.begin(generation, &inputs, meeting[0].language.as_deref(), sink);

    let mut collected = Vec::new();
    let steps = (sources.iter())
        .map(|(_, from)| from.samples.len().div_ceil(from.batch()))
        .max()
        .unwrap_or(0);
    let mut heard = 0;
    for step in 0..steps {
        if live {
            let due = Duration::from_millis(100) * (step as u32 + 1);
            thread::sleep(due.saturating_sub(begin.elapsed()));
        }
        // Without a clock, stay at most 8 s ahead, which the queue can hold.
        while !live && step > heard + 80 {
            let (at, event) = received.recv().expect("the worker runs");
            let reached = match event {
                SpeechEvent::Heard { through_frame, .. } => through_frame,
                SpeechEvent::Revised { end_frame, .. } | SpeechEvent::Gap { end_frame, .. } => {
                    end_frame
                }
                SpeechEvent::Engine { .. }
                | SpeechEvent::Opened { .. }
                | SpeechEvent::Ended { .. } => 0,
            };
            heard = heard.max(reached as usize / meeting[0].batch());
            collected.push((at, event));
        }
        for (source, from) in &sources {
            if let Some(samples) = from.samples.chunks(from.batch()).nth(step) {
                worker.feed(
                    generation,
                    *source,
                    (step * from.batch()) as u64,
                    Duration::ZERO,
                    samples,
                );
            }
        }
    }
    let cutoffs: Vec<_> = (sources.iter())
        .map(|(source, from)| Cutoff {
            source: *source,
            frames: from.samples.len() as u64,
        })
        .collect();
    let stop = begin.elapsed().as_secs_f64();
    worker.stop(generation, &cutoffs, SPEECH_DEADLINE);
    collected.extend(received);

    let mut starts = [0.0; 2];
    for (at, event) in collected {
        let at = at.as_secs_f64();
        match event {
            SpeechEvent::Opened {
                source,
                start_frame,
                ..
            } => starts[source as usize] = meeting[source as usize].seconds(start_frame),
            SpeechEvent::Revised {
                source,
                end_frame,
                text,
                is_final,
                ..
            } => {
                let from = &meeting[source as usize];
                let text = text.as_str().replace('\\', "\\\\").replace('"', "\\\"");
                let _ = writeln!(
                    lines,
                    r#"{{"type":"result","source":"{}","start":{},"end":{},"final":{is_final},"text":"{}","at":{at}}}"#,
                    from.id,
                    starts[source as usize],
                    from.seconds(end_frame),
                    text.replace(char::is_control, " "),
                );
            }
            SpeechEvent::Engine { works: true } => {}
            SpeechEvent::Engine { works: false } | SpeechEvent::Gap { .. } => {
                println!("{} {at:.2} {event:?}", meeting[0].id);
            }
            SpeechEvent::Ended { complete } => {
                if live || !complete {
                    let drain = at - stop;
                    println!("{} {event:?}, {drain:.2} s after Stop", meeting[0].id);
                }
            }
            SpeechEvent::Heard { .. } => {}
        }
    }
}
