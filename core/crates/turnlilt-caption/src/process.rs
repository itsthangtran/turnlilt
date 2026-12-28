//! Runs the model in a helper process and talks to it over pipes. The process has the shape of the
//! speech helper's client.

use std::io::{self, BufReader, ErrorKind, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use turnlilt_core::UserText;
use turnlilt_core::caption::Unavailable;

use crate::{Engine, Failure, Limit};

/// The name of the model file in the model folder. `models.json` decides which model has it.
pub const CAPTION_MODEL: &str = "translate.gguf";

/// How often a running call looks whether its limit was shortened.
const LOOK_AGAIN: Duration = Duration::from_millis(100);
// What a message of the helper is.
const DONE: u8 = 1;
const PART: u8 = 2;
/// No answer is longer. A length above this is not an answer.
const LONGEST_ANSWER: u32 = 1 << 20;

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
    /// `program` is `turnlilt-caption-engine`, `models` the folder with the model file.
    pub fn new(program: PathBuf, models: PathBuf) -> Self {
        Self {
            program,
            models,
            helper: None,
        }
    }

    fn start(&self) -> io::Result<Helper> {
        let mut child = Command::new(&self.program)
            .arg(self.models.join(CAPTION_MODEL))
            // Variables can make a native library write what it is given into files.
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null()) // native code can print what it was given
            .spawn()?;
        let input = child.stdin.take().expect("piped above");
        let output = BufReader::new(child.stdout.take().expect("piped above"));
        let (limit, limits) = mpsc::channel();
        thread::Builder::new()
            .name("turnlilt-caption-limit".into())
            .spawn(move || watch(child, &limits))?;
        Ok(Helper {
            input,
            output,
            limit,
        })
    }
}

impl Helper {
    /// Ends the process if this is not over within the limit.
    fn within<T>(
        &mut self,
        limit: &Limit,
        exchange: impl FnOnce(&mut Self) -> io::Result<T>,
    ) -> io::Result<T> {
        let _ = self.limit.send(Some(limit.clone()));
        let answer = exchange(self);
        let _ = self.limit.send(None);
        answer
    }

    /// Reads messages up to the one that ends the answer. `None` when the engine refused the text
    /// and still works.
    fn read_answer(&mut self, so_far: &mut dyn FnMut(&str)) -> io::Result<Option<Vec<u8>>> {
        let mut parts = Vec::new();
        loop {
            let mut header = [0; 5];
            self.output.read_exact(&mut header)?;
            let [kind, length @ ..] = header;
            let length = u32::from_le_bytes(length);
            if kind > PART || length > LONGEST_ANSWER {
                return Err(ErrorKind::InvalidData.into());
            }
            let from = if kind == PART { parts.len() } else { 0 };
            if from + length as usize > LONGEST_ANSWER as usize {
                return Err(ErrorKind::InvalidData.into());
            }
            if kind == PART {
                parts.resize(from + length as usize, 0);
                self.output.read_exact(&mut parts[from..])?;
                // The last bytes can be a part of a character.
                so_far(parts.utf8_chunks().next().map_or("", |chunk| chunk.valid()));
                continue;
            }
            let mut body = vec![0; length as usize];
            self.output.read_exact(&mut body)?;
            return Ok((kind == DONE).then_some(body));
        }
    }

    fn ask(
        &mut self,
        system: &str,
        user: &str,
        so_far: &mut dyn FnMut(&str),
    ) -> io::Result<Option<Vec<u8>>> {
        let mut request = Vec::with_capacity(8 + system.len() + user.len());
        for text in [system, user] {
            let length = u32::try_from(text.len()).map_err(|_| ErrorKind::InvalidInput)?;
            request.extend(length.to_le_bytes());
        }
        request.extend(system.as_bytes());
        request.extend(user.as_bytes());
        self.input.write_all(&request)?;
        self.input.flush()?;
        self.read_answer(so_far)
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
    fn load(&mut self, limit: &Limit) -> Result<(), Unavailable> {
        if !self.models.join(CAPTION_MODEL).is_file() {
            return Err(Unavailable::NoModel);
        }
        if self.helper.is_none() {
            let started = self.start().and_then(|mut helper| {
                helper.within(limit, |helper| helper.read_answer(&mut |_| {}))?;
                Ok(helper)
            });
            self.helper = started.ok();
        }
        (self.helper.as_ref())
            .map(|_| ())
            .ok_or(Unavailable::NotWorking)
    }

    fn answer(
        &mut self,
        system: &str,
        user: &str,
        limit: &Limit,
        so_far: &mut dyn FnMut(&str),
    ) -> Result<UserText, Failure> {
        // Dropping the helper after an error ends its process.
        let mut helper = self.helper.take().ok_or(Failure::Lost)?;
        let answer = helper
            .within(limit, |helper| helper.ask(system, user, so_far))
            .map_err(|_| Failure::Lost)?;
        self.helper = Some(helper);
        let answer = answer.ok_or(Failure::Refused)?;
        let answer = String::from_utf8(answer).map_err(|_| Failure::Refused)?;
        Ok(answer.into())
    }

    fn release(&mut self) {
        self.helper = None;
    }
}
