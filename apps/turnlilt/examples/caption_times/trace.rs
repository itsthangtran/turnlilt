//! Writes down when each engine worked and what the captions showed, one JSON object per line. Times
//! are seconds since the trace began. It holds every word of the recording, so use made-up ones.

use std::error::Error;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{LineWriter, Write as _};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use turnlilt_app::capture::Engines;
use turnlilt_caption::CaptionWorker;
use turnlilt_core::UserText;
use turnlilt_core::caption::{Translate, TranslateSink, TranslationRequest, Unavailable};
use turnlilt_speech::{SpeechWorker, Words};

#[derive(Clone)]
pub struct Trace {
    began: Instant,
    /// `None` when nobody asked for a trace.
    file: Option<Arc<Mutex<LineWriter<File>>>>,
}

pub enum Value<'a> {
    Number(f64),
    Text(&'a str),
}

impl Trace {
    pub fn new(file: Option<&str>) -> Result<Self, Box<dyn Error>> {
        let file = file.map(File::create).transpose()?;
        Ok(Self {
            began: Instant::now(),
            file: file.map(|file| Arc::new(Mutex::new(LineWriter::new(file)))),
        })
    }

    pub fn seconds(&self, at: Instant) -> f64 {
        at.saturating_duration_since(self.began).as_secs_f64()
    }

    /// Something that began at this time and is over now.
    pub fn write(&self, kind: &str, began: Instant, fields: &[(&str, Value)]) {
        let Some(file) = &self.file else {
            return;
        };
        let (at, took) = (self.seconds(began), began.elapsed().as_secs_f64());
        let mut line = format!(r#"{{"kind":"{kind}","at":{at:.4},"took":{took:.4}"#);
        for (name, value) in fields {
            let _ = match value {
                Value::Number(number) => write!(line, r#","{name}":{number}"#),
                Value::Text(text) => write!(line, r#","{name}":"{}""#, escaped(text)),
            };
        }
        line.push_str("}\n");
        let mut file = file.lock().unwrap_or_else(PoisonError::into_inner);
        if let Err(error) = file.write_all(line.as_bytes()) {
            eprintln!("the trace is incomplete: {error}");
        }
    }
}

fn escaped(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '"' | '\\' => escaped.extend(['\\', letter]),
            _ if letter.is_control() => {
                let _ = write!(escaped, "\\u{:04x}", u32::from(letter));
            }
            _ => escaped.push(letter),
        }
    }
    escaped
}

/// The engines of the app, as [`Engines::of`] makes them, with a note of every call.
pub fn engines(app: &str, trace: &Trace) -> Engines {
    let contents = Path::new(app).join("Contents");
    let helper = |name| contents.join("Helpers").join(name);
    let models = |name| contents.join("Resources").join(name);
    let speech = turnlilt_speech::EngineProcess::new(
        helper("turnlilt-speech-engine"), //
        models("speech"),
    );
    let captions =
        turnlilt_caption::EngineProcess::new(helper("turnlilt-caption-engine"), models("caption"));
    let speech = SpeechWorker::new(Timed(speech, trace.clone())).ok();
    let captions = CaptionWorker::new(Timed(captions, trace.clone())).ok();
    Engines {
        speech: speech.map(|worker| Arc::new(worker) as _),
        translator: captions.map(|worker| Arc::new(Asked(worker, trace.clone())) as _),
    }
}

struct Timed<E>(E, Trace);

impl<E: turnlilt_speech::Engine> turnlilt_speech::Engine for Timed<E> {
    fn load(&mut self, limit: &turnlilt_speech::Limit) -> bool {
        self.0.load(limit)
    }

    fn detect(
        &mut self,
        detector: u32,
        fresh: bool,
        audio: &[f32],
        limit: &turnlilt_speech::Limit,
    ) -> Result<Vec<f32>, turnlilt_speech::Failure> {
        let began = Instant::now();
        let result = self.0.detect(detector, fresh, audio, limit);
        self.1
            .write("detect", began, &[("seconds", length(audio.len()))]);
        result
    }

    fn transcribe(
        &mut self,
        audio: &[f32],
        language: Option<&str>,
        limit: &turnlilt_speech::Limit,
    ) -> Result<Words, turnlilt_speech::Failure> {
        let began = Instant::now();
        let result = self.0.transcribe(audio, language, limit);
        let text = result.as_ref().map_or("", |words| words.text.as_str());
        self.1.write(
            "recognize",
            began,
            &[
                ("seconds", length(audio.len())),
                ("text", Value::Text(text)),
            ],
        );
        result
    }

    fn release(&mut self) {
        self.0.release();
    }
}

impl<E: turnlilt_caption::Engine> turnlilt_caption::Engine for Timed<E> {
    fn load(&mut self, limit: &turnlilt_caption::Limit) -> Result<(), Unavailable> {
        self.0.load(limit)
    }

    fn answer(
        &mut self,
        system: &str,
        user: &str,
        limit: &turnlilt_caption::Limit,
        written: &mut dyn FnMut(&str),
    ) -> Result<UserText, turnlilt_caption::Failure> {
        let began = Instant::now();
        let result = self.0.answer(system, user, limit, written);
        let answer = result.as_ref().map_or("", |answer| answer.as_str());
        let fields = [("user", Value::Text(user)), ("answer", Value::Text(answer))];
        self.1.write("translate", began, &fields);
        result
    }

    fn release(&mut self) {
        self.0.release();
    }
}

fn length(samples: usize) -> Value<'static> {
    Value::Number(samples as f64 / f64::from(turnlilt_speech::RATE))
}

/// Notes when the captions gave a line away.
struct Asked(CaptionWorker, Trace);

impl Translate for Asked {
    fn prepare(&self, sink: TranslateSink) {
        self.0.prepare(sink);
    }

    fn release(&self) {
        self.0.release();
    }

    fn translate(&self, request: TranslationRequest) {
        let line = [
            ("segment", Value::Number(request.line.segment.0 as f64)),
            ("sentence", Value::Number(f64::from(request.line.sentence))),
            ("text", Value::Text(request.text.as_str())),
        ];
        self.1.write("ask", Instant::now(), &line);
        self.0.translate(request);
    }

    fn stop(&self) {
        self.0.stop();
    }
}
