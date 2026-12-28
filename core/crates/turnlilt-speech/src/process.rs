//! Runs the engine in a helper process and talks to it over pipes.

use std::io::{self, BufReader, ErrorKind};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use crate::{DETECTOR_FRAME, Engine, Failure, Limit, Words};

/// Names in the model folder. `scripts/fetch-models.mjs` decides which model has which name.
pub const SPEECH_MODEL: &str = "speech.gguf";
pub const VOICE_MODEL: &str = "voice.gguf";

/// How often a running call looks whether Stop has shortened its limit.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// An [`Engine`] in its own process. A call that fails or runs out of time ends that process, and
/// loading starts another.
pub struct EngineProcess {
    program: PathBuf,
    models: PathBuf,
    helper: Option<Helper>,
}

struct Helper {
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    /// Sends the limit of each call to the watchdog, and `None` when the call is over. Closing it
    /// ends the process.
    limit: Sender<Option<Limit>>,
}

impl EngineProcess {
    /// `program` is `turnlilt-speech-engine`, `models` the folder with both model files.
    pub fn new(program: PathBuf, models: PathBuf) -> Self {
        Self {
            program,
            models,
            helper: None,
        }
    }

    fn start(&self) -> io::Result<Helper> {
        let mut child = Command::new(&self.program)
            .arg(&self.models)
            // The runtime reads variables, and one makes it write the meeting into files.
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null()) // native code can print what it recognized
            .spawn()?;
        let input = child.stdin.take().expect("piped above");
        let output = BufReader::new(child.stdout.take().expect("piped above"));
        let (limit, limits) = mpsc::channel();
        thread::Builder::new()
            .name("turnlilt-speech-limit".into())
            .spawn(move || watch(child, &limits))?;
        Ok(Helper {
            input,
            output,
            limit,
        })
    }

    fn call(&mut self, request: &protocol::Request, limit: &Limit) -> Result<Vec<u8>, Failure> {
        // Dropping the helper after an error ends its process.
        let mut helper = self.helper.take().ok_or(Failure::Lost)?;
        let answer = helper
            .within(limit, |helper| {
                protocol::write_request(&mut helper.input, request)?;
                protocol::read_answer(&mut helper.output)
            })
            .map_err(|_| Failure::Lost)?;
        self.helper = Some(helper);
        answer.ok_or(Failure::Refused)
    }
}

impl Helper {
    /// Ends the process if this is not over within the limit. An answer of `None` means that the
    /// engine refused this audio and still works.
    fn within(
        &mut self,
        limit: &Limit,
        exchange: impl FnOnce(&mut Self) -> io::Result<Option<Vec<u8>>>,
    ) -> io::Result<Option<Vec<u8>>> {
        let _ = self.limit.send(Some(limit.clone()));
        let answer = exchange(self);
        let _ = self.limit.send(None);
        answer
    }
}

/// Owns the process. Ending it also ends a read or write that waits for it.
fn watch(mut child: Child, limits: &Receiver<Option<Limit>>) {
    let mut running: Option<Limit> = None;
    loop {
        let received = match &running {
            None => limits.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(limit) => limits.recv_timeout(limit.left().min(LOOK_AGAIN)),
        };
        match received {
            Ok(limit) => running = limit,
            Err(RecvTimeoutError::Timeout)
                if running
                    .as_ref()
                    .is_some_and(|limit| !limit.left().is_zero()) => {}
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

impl Engine for EngineProcess {
    fn load(&mut self, limit: &Limit) -> bool {
        if self.helper.is_none() {
            let started = self.start().and_then(|mut helper| {
                helper.within(limit, |helper| protocol::read_answer(&mut helper.output))?;
                Ok(helper)
            });
            self.helper = started.ok();
        }
        self.helper.is_some()
    }

    fn detect(
        &mut self,
        detector: u32,
        fresh: bool,
        audio: &[f32],
        limit: &Limit,
    ) -> Result<Vec<f32>, Failure> {
        let request = protocol::Request::Detect {
            detector,
            fresh,
            audio: audio.into(),
        };
        let probabilities: Vec<f32> = protocol::samples(&self.call(&request, limit)?).collect();
        if probabilities.len() == audio.len() / DETECTOR_FRAME {
            Ok(probabilities)
        } else {
            Err(Failure::Refused)
        }
    }

    fn transcribe(
        &mut self,
        audio: &[f32],
        language: Option<&str>,
        limit: &Limit,
    ) -> Result<Words, Failure> {
        let request = protocol::Request::Transcribe {
            language: language.unwrap_or_default().into(),
            audio: audio.into(),
        };
        let answer = self.call(&request, limit)?;
        protocol::read_words(&answer).ok_or(Failure::Refused)
    }

    fn release(&mut self) {
        self.helper = None;
    }
}

/// The messages between both processes, which always come from the same build. The helper sends one
/// empty answer once it is ready, and then one answer for each request. Numbers are
/// little endian. An answer begins with one byte, 1 for success, and the length of the rest.
pub mod protocol {
    use std::borrow::Cow;
    use std::io::{Read, Write};

    use super::{ErrorKind, io};
    use crate::Words;

    pub enum Request<'a> {
        Detect {
            detector: u32,
            fresh: bool,
            audio: Cow<'a, [f32]>,
        },
        /// An empty language means that the engine detects it.
        Transcribe {
            language: Cow<'a, str>,
            audio: Cow<'a, [f32]>,
        },
    }

    const DETECT: u8 = 0;
    const DETECT_FRESH: u8 = 1;
    const TRANSCRIBE: u8 = 2;

    pub fn samples(bytes: &[u8]) -> impl Iterator<Item = f32> + '_ {
        let (chunks, _) = bytes.as_chunks();
        chunks.iter().copied().map(f32::from_le_bytes)
    }

    pub fn bytes(samples: &[f32]) -> Vec<u8> {
        samples
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect()
    }

    /// Kind, detector or language length, audio length, language, audio.
    pub fn write_request(output: &mut impl Write, request: &Request) -> io::Result<()> {
        let (kind, number, language, audio) = match request {
            Request::Detect {
                detector,
                fresh,
                audio,
            } => {
                let kind = if *fresh { DETECT_FRESH } else { DETECT };
                (kind, *detector, "", audio)
            }
            Request::Transcribe { language, audio } => {
                (TRANSCRIBE, language.len() as u32, &**language, audio)
            }
        };
        let mut message = vec![kind];
        message.extend(number.to_le_bytes());
        message.extend((audio.len() as u32).to_le_bytes());
        message.extend(language.as_bytes());
        message.extend(bytes(audio));
        output.write_all(&message)?;
        output.flush()
    }

    /// `None` when the other side closed the pipe.
    pub fn read_request(input: &mut impl Read) -> io::Result<Option<Request<'static>>> {
        let mut kind = [0];
        if input.read(&mut kind)? == 0 {
            return Ok(None);
        }
        let number = read_number(input)?;
        let count = read_number(input)? as usize;
        let language = match kind[0] {
            TRANSCRIBE => String::from_utf8(read_bytes(input, number as usize)?)
                .map_err(|_| io::Error::from(ErrorKind::InvalidData))?,
            _ => String::new(),
        };
        let audio = samples(&read_bytes(input, count * size_of::<f32>())?).collect();
        Ok(Some(match kind[0] {
            TRANSCRIBE => Request::Transcribe {
                language: language.into(),
                audio,
            },
            kind => Request::Detect {
                detector: number,
                fresh: kind == DETECT_FRESH,
                audio,
            },
        }))
    }

    pub fn write_answer(output: &mut impl Write, answer: Option<&[u8]>) -> io::Result<()> {
        let body = answer.unwrap_or_default();
        output.write_all(&[u8::from(answer.is_some())])?;
        output.write_all(&(body.len() as u32).to_le_bytes())?;
        output.write_all(body)?;
        output.flush()
    }

    pub fn read_answer(input: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
        let mut succeeded = [0];
        input.read_exact(&mut succeeded)?;
        let length = read_number(input)? as usize;
        let body = read_bytes(input, length)?;
        Ok((succeeded[0] == 1).then_some(body))
    }

    /// The language, the times and the text, each after a line break.
    pub fn words(words: &Words) -> Vec<u8> {
        let mut answer = words.language.clone().unwrap_or_default();
        answer.push('\n');
        for (start, end) in &words.times {
            answer.push_str(&format!("{start}-{end} "));
        }
        answer.push('\n');
        answer.push_str(words.text.as_str());
        answer.into_bytes()
    }

    /// `None` if this is no such answer.
    pub fn read_words(answer: &[u8]) -> Option<Words> {
        let (language, rest) = str::from_utf8(answer).ok()?.split_once('\n')?;
        let (times, text) = rest.split_once('\n')?;
        let time = |time: &str| {
            let (start, end) = time.split_once('-')?;
            Some((start.parse().ok()?, end.parse().ok()?))
        };
        Some(Words {
            text: text.trim().into(),
            language: (!language.is_empty()).then(|| language.to_owned()),
            times: times.split_whitespace().map(time).collect::<Option<_>>()?,
        })
    }

    fn read_number(input: &mut impl Read) -> io::Result<u32> {
        let mut number = [0; 4];
        input.read_exact(&mut number)?;
        Ok(u32::from_le_bytes(number))
    }

    fn read_bytes(input: &mut impl Read, count: usize) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0; count];
        input.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}
