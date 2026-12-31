//! Plays a recorded call through the real core, speech engine, translator and captions, and prints
//! the time from the end of each spoken sentence to its Vietnamese. Opens no window and no audio
//! device. It takes as long as the recording.
//!
//!     cargo run --release -p turnlilt-app --example caption_times -- <Turnlilt.app> <folder>
//!         [--times <n>] [--english] [--trace <file>]
//!
//! `caption_times/make-call.mjs` makes the folder. `--times` plays the recording so many times in one
//! meeting. `--english` turns Vietnamese off, as in the settings, and only the trace tells something
//! then. `--trace` writes when each engine worked, every text and every caption, for
//! `caption_times/score-trace.mjs`.

#[path = "caption_times/trace.rs"]
mod trace;

use std::error::Error;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use std::{env, fs};

use turnlilt_app::captioner::Captioner;
use turnlilt_capture_macos::{Report, Script};
use turnlilt_core::audio::CaptureInput;
use turnlilt_core::caption::{Translate, TranslationEvent};
use turnlilt_core::captions::Vietnamese;
use turnlilt_core::session::{Cutoff, Generation, Inputs, MeetingSetup, Source};
use turnlilt_core::speech::{Speech, SpeechAnswer, SpeechSink};
use turnlilt_core::{CaptionStyle, Core, Platform, Presentation};

use trace::{Trace, Value};

const RATE: u32 = 16_000;
const GOAL: f64 = 2.0;
const LOAD: Duration = Duration::from_secs(300);

/// Gives the engine the recording in place of what the made-up inputs deliver.
struct Recorded {
    engine: Arc<dyn Speech>,
    /// In the order of [`Source::ALL`].
    samples: [Vec<f32>; 2],
    /// When the first frame of the call was captured.
    began: Mutex<Option<Instant>>,
}

impl Speech for Recorded {
    fn prepare(&self, answer: SpeechAnswer) {
        self.engine.prepare(answer);
    }

    fn release(&self) {
        self.engine.release();
    }

    fn begin(
        &self,
        generation: Generation,
        inputs: &[(Source, u32)],
        language: Option<&str>,
        sink: SpeechSink,
    ) {
        self.engine.begin(generation, inputs, language, sink);
    }

    fn feed(
        &self,
        generation: Generation,
        source: Source,
        frame: u64,
        waited: Duration,
        samples: &[f32],
    ) {
        let end = frame as usize + samples.len();
        if source == Source::SystemAudio {
            // The batch that came with the least delay is nearest to the truth.
            let began = Instant::now().checked_sub(Duration::from_secs_f64(seconds(end)));
            let mut known = self.began.lock().unwrap_or_else(PoisonError::into_inner);
            *known = known.map_or(began, |known| began.map(|began| known.min(began)));
        }
        let index = usize::from(source == Source::ALL[1]);
        let mut recorded = self.samples[index]
            .get(frame as usize..)
            .unwrap_or(&[])
            .to_vec();
        recorded.resize(samples.len(), 0.0);
        self.engine
            .feed(generation, source, frame, waited, &recorded);
    }

    fn end_input(&self, generation: Generation, cutoff: Cutoff) {
        self.engine.end_input(generation, cutoff);
    }

    fn stop(&self, generation: Generation, cutoffs: &[Cutoff], limit: Duration) {
        self.engine.stop(generation, cutoffs, limit);
    }
}

struct Player {
    speech: Arc<Recorded>,
    translator: Arc<dyn Translate>,
}

impl Platform for Player {
    fn input(&self, _: Source, report: Report) -> Box<dyn CaptureInput> {
        let script = Script {
            rate: RATE,
            tone: None,
            ..Script::default()
        };
        turnlilt_capture_macos::synthetic(script, report)
    }

    fn now(&self) -> u64 {
        turnlilt_capture_macos::now()
    }

    fn speech(&self) -> Option<Arc<dyn Speech>> {
        Some(Arc::clone(&self.speech) as _)
    }

    fn translator(&self) -> Option<Arc<dyn Translate>> {
        Some(Arc::clone(&self.translator))
    }
}

enum Event {
    Changed,
    Translation(TranslationEvent),
}

/// A sentence with its Vietnamese on the screen, in seconds from the first frame.
struct Shown {
    from: f64,
    until: f64,
    english: String,
    vietnamese: String,
}

fn seconds(frame: usize) -> f64 {
    frame as f64 / f64::from(RATE)
}

/// The samples of a file that `make-call.mjs` wrote: 16-bit mono at [`RATE`] after 44 bytes.
fn read(file: &str) -> Result<Vec<f32>, Box<dyn Error>> {
    let bytes = fs::read(file)?;
    let data = bytes.get(44..).ok_or("not a recording")?;
    let samples = data.as_chunks().0.iter();
    Ok(samples
        .map(|&pair| f32::from(i16::from_le_bytes(pair)) / 32768.0)
        .collect())
}

fn words(text: &str) -> Vec<String> {
    let words = text.split(|c: char| !c.is_alphanumeric() && c != '\'');
    let words = words.filter(|word| !word.is_empty());
    words.map(str::to_lowercase).collect()
}

/// How many of the last six words of a sentence come in this order in a caption, as a share.
fn share(spoken: &[String], caption: &[String]) -> f64 {
    let tail = &spoken[spoken.len().saturating_sub(6)..];
    let mut row = vec![0_u32; caption.len() + 1];
    for word in tail {
        let mut diagonal = 0;
        for (index, other) in caption.iter().enumerate() {
            let above = row[index + 1];
            row[index + 1] = if word == other {
                diagonal + 1
            } else {
                above.max(row[index])
            };
            diagonal = above;
        }
    }
    f64::from(row[caption.len()]) / tail.len() as f64
}

fn report(name: &str, mut values: Vec<f64>) {
    values.sort_by(f64::total_cmp);
    let at = |share: f64| values[((values.len() - 1) as f64 * share).round() as usize];
    if !values.is_empty() {
        println!(
            "{name}: median {:.2}, p95 {:.2}, most {:.2}",
            at(0.5),
            at(0.95),
            at(1.0)
        );
    }
}

struct Options {
    app: String,
    folder: String,
    times: usize,
    english: bool,
    trace: Option<String>,
}

fn options() -> Result<Options, Box<dyn Error>> {
    const USAGE: &str =
        "usage: caption_times <Turnlilt.app> <folder> [--times <n>] [--english] [--trace <file>]";
    let mut arguments = env::args().skip(1);
    let mut options = Options {
        app: arguments.next().ok_or(USAGE)?,
        folder: arguments.next().ok_or(USAGE)?,
        times: 1,
        english: false,
        trace: None,
    };
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--times" => options.times = arguments.next().ok_or(USAGE)?.parse()?,
            "--english" => options.english = true,
            "--trace" => options.trace = Some(arguments.next().ok_or(USAGE)?),
            _ => return Err(USAGE.into()),
        }
    }
    Ok(options)
}

/// Writes the texts of the transcript that are new since the last call.
fn note_texts(trace: &Trace, core: &Core, known: &mut Vec<(u64, u32, bool)>) {
    let state = core.state();
    let Some(transcript) = state.transcript.as_deref() else {
        return;
    };
    for segment in &transcript.segments {
        let is = (segment.id.0, segment.revision, segment.is_final);
        let last = known.iter_mut().find(|it| it.0 == is.0);
        match last {
            Some(last) if *last == is => continue,
            Some(last) => *last = is,
            None => known.push(is),
        }
        let source = usize::from(segment.source == Source::ALL[1]);
        let fields = [
            ("segment", Value::Number(is.0 as f64)),
            ("source", Value::Number(source as f64)),
            (
                "start",
                Value::Number(seconds(segment.start_frame as usize)),
            ),
            ("end", Value::Number(seconds(segment.end_frame as usize))),
            ("final", Value::Number(f64::from(u8::from(is.2)))),
            (
                "at_pause",
                Value::Number(f64::from(u8::from(segment.at_pause))),
            ),
            ("text", Value::Text(segment.text.as_str())),
        ];
        trace.write("text", Instant::now(), &fields);
    }
}

fn play(options: &Options) -> Result<Vec<Shown>, Box<dyn Error>> {
    let folder = &options.folder;
    let trace = Trace::new(options.trace.as_deref())?;
    let engines = trace::engines(&options.app, &trace);
    let speech = Arc::new(Recorded {
        engine: engines.speech.ok_or("no speech engine")?,
        samples: Source::ALL
            .map(|source| match source {
                Source::Microphone => read(&format!("{folder}/mic.wav")),
                Source::SystemAudio => read(&format!("{folder}/call.wav")),
            })
            .into_iter()
            .map(|samples| samples.map(|samples| samples.repeat(options.times)))
            .collect::<Result<Vec<_>, _>>()?
            .try_into()
            .map_err(|_| "two recordings")?,
        began: Mutex::default(),
    });
    let translator = engines.translator.ok_or("no translator")?;
    let (sender, events) = mpsc::channel();
    // A first load takes long and would measure the disk.
    if !options.english {
        let loading = Instant::now();
        let loaded = sender.clone();
        translator.prepare(Box::new(move |event| {
            drop(loaded.send(Event::Translation(event)))
        }));
        match events.recv_timeout(LOAD)? {
            Event::Translation(TranslationEvent::Ready) => {}
            _ => return Err("the translator does not work".into()),
        }
        println!(
            "translator loaded in {:.1} s",
            loading.elapsed().as_secs_f64()
        );
    }

    let length = Duration::from_secs_f64(seconds(
        speech.samples[0].len().max(speech.samples[1].len()),
    ));
    let profile = tempfile::tempdir()?;
    let platform = Player {
        speech: Arc::clone(&speech),
        translator,
    };
    let core = Core::open_with(profile.path(), Arc::new(platform))?;
    let style = CaptionStyle {
        vietnamese: !options.english,
        ..CaptionStyle::default()
    };
    core.set_captions("caption-times", style)?;
    let changed = sender.clone();
    let _subscription = core.on_change(move || drop(changed.send(Event::Changed)));
    let mut captioner = Captioner::new(core.translator());
    core.start_meeting(MeetingSetup {
        title: "Recording".into(),
        inputs: Inputs::Both,
    });

    let mut shown: Vec<(Instant, Instant, String, String)> = Vec::new();
    let mut is_shown = false;
    let (mut texts, mut seen) = (Vec::new(), None);
    let mut due = None;
    let begun = |speech: &Recorded| *speech.began.lock().unwrap_or_else(PoisonError::into_inner);
    let opened = Instant::now();
    loop {
        let now = Instant::now();
        let end = begun(&speech).map(|began| began + length + Duration::from_secs(1));
        if end.is_some_and(|end| now >= end) {
            break;
        }
        if end.is_none() && opened.elapsed() > LOAD {
            return Err(format!(
                "the meeting did not start: {:?}",
                core.state().meeting.phase
            )
            .into());
        }
        let wait = due.map_or(Duration::from_secs(1), |due: Instant| {
            due.saturating_duration_since(now)
        });
        match events.recv_timeout(wait.min(Duration::from_secs(1))) {
            Ok(Event::Translation(event)) => captioner.hear(event, Instant::now()),
            Ok(Event::Changed) => {
                note_texts(&trace, &core, &mut texts);
                let answers = sender.clone();
                let sink =
                    || Box::new(move |event| drop(answers.send(Event::Translation(event)))) as _;
                captioner.follow(&core.state(), sink, Instant::now());
            }
            Err(_) => {}
        }
        let now = Instant::now();
        let (view, next) = captioner.view(Presentation::Visible, now);
        due = next;
        let read_now = view.sentences[view.live].last().cloned();
        if read_now != seen {
            let (english, vietnamese) = match read_now.as_deref() {
                Some(caption) => (
                    caption.english.as_str(),
                    match &caption.vietnamese {
                        Vietnamese::Text(text) => text.as_str(),
                        _ => "",
                    },
                ),
                None => ("", ""),
            };
            let fields = [
                ("english", Value::Text(english)),
                ("vietnamese", Value::Text(vietnamese)),
            ];
            trace.write("view", now, &fields);
            seen.clone_from(&read_now);
        }
        let pair = read_now
            .as_ref()
            .and_then(|caption| match &caption.vietnamese {
                Vietnamese::Text(text) => Some((
                    caption.english.as_str().to_owned(),
                    text.as_str().to_owned(),
                )),
                _ => None,
            });
        let last = shown.last_mut().filter(|_| is_shown);
        match (pair, last) {
            (Some(pair), Some(last)) if last.3 == pair.1 => last.1 = now,
            (Some((english, vietnamese)), last) => {
                if let Some(last) = last {
                    last.1 = now;
                }
                shown.push((now, now, english, vietnamese));
                is_shown = true;
            }
            (None, Some(last)) => {
                last.1 = now;
                // It stays while a second part is written after it.
                is_shown = read_now.is_some_and(|caption| {
                    words(caption.english.as_str()).starts_with(&words(&last.2))
                });
            }
            (None, None) => {}
        }
    }
    captioner.release();
    core.quit();
    let began = begun(&speech).ok_or("nothing was heard")?;
    trace.write("began", began, &[]);
    let at = |time: Instant| time.saturating_duration_since(began).as_secs_f64();
    let shown = shown
        .into_iter()
        .map(|(from, until, english, vietnamese)| Shown {
            from: at(from),
            until: at(until),
            english,
            vietnamese,
        });
    Ok(shown.collect())
}

fn main() -> Result<(), Box<dyn Error>> {
    let options = options()?;
    let folder = &options.folder;
    let spoken = fs::read_to_string(format!("{folder}/sentences.tsv"))?;
    let length = seconds(read(&format!("{folder}/call.wav"))?.len());
    let shown = play(&options)?;
    if options.english {
        return Ok(());
    }
    let captions: Vec<_> = shown.iter().map(|it| words(&it.english)).collect();
    let (mut delays, mut lasted, mut total, mut late) = (Vec::new(), Vec::new(), 0, 0);
    let rounds = (0..options.times).flat_map(|round| spoken.lines().map(move |line| (round, line)));
    for (round, line) in rounds {
        let (end, text) = line
            .split_once('\t')
            .ok_or("a sentence needs its end and its words")?;
        let end = end.parse::<f64>()? + round as f64 * length;
        let sentence = words(text);
        total += 1;
        // The same passages come more than once, so only captions near the sentence count.
        let near = shown
            .iter()
            .zip(&captions)
            .filter(|(it, _)| (end - 1.0..end + 20.0).contains(&it.from));
        let mut best: Option<(&Shown, f64)> = None;
        for (it, caption) in near {
            let share = share(&sentence, caption);
            if share >= 0.66 && best.is_none_or(|(_, known)| share > known + 0.01) {
                best = Some((it, share));
            }
        }
        match best {
            Some((it, _)) => {
                let delay = it.from - end;
                late += usize::from(delay > GOAL);
                delays.push(delay);
                lasted.push(it.until - it.from);
                println!(
                    "{end:.2}\t{delay:.2}\t{:.2}\t{text}\t{}",
                    it.until - it.from,
                    it.vietnamese
                );
            }
            None => println!("{end:.2}\tnever\t\t{text}"),
        }
    }
    let within = delays.len() - late;
    println!(
        "\n{total} sentences, {} with Vietnamese, {within} within {GOAL} s ({:.0}%)",
        delays.len(),
        100.0 * within as f64 / f64::from(total.max(1))
    );
    println!(
        "on the screen for less than 1 s: {}",
        lasted.iter().filter(|it| **it < 1.0).count()
    );
    report(
        "seconds from the end of a sentence to its Vietnamese",
        delays,
    );
    Ok(())
}
