use std::io::{self, ErrorKind, Read, Write};
use std::path::PathBuf;

use turnlilt_core::UserText;
use turnlilt_core::caption::Unavailable;
use turnlilt_helper::Helper;

use crate::{Engine, Failure, Limit};

/// The name of the model file in the model folder. `models.json` decides which model has it.
pub const CAPTION_MODEL: &str = "translate.gguf";

const MESSAGE_DONE: u8 = 1;
const MESSAGE_PART: u8 = 2;
const LONGEST_ANSWER: u32 = 1 << 20;

/// An [`Engine`] in its own process. A call that fails or runs out of time ends that process, and
/// loading starts another.
pub struct EngineProcess {
    program: PathBuf,
    models: PathBuf,
    helper: Option<Helper>,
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
}

fn write_request(input: &mut impl Write, system: &str, user: &str) -> io::Result<()> {
    let mut request = Vec::with_capacity(8 + system.len() + user.len());
    for text in [system, user] {
        let length = u32::try_from(text.len()).map_err(|_| ErrorKind::InvalidInput)?;
        request.extend(length.to_le_bytes());
    }
    request.extend(system.as_bytes());
    request.extend(user.as_bytes());
    input.write_all(&request)?;
    input.flush()
}

fn read_answer(
    output: &mut impl Read,
    so_far: &mut dyn FnMut(&str),
) -> io::Result<Option<Vec<u8>>> {
    let mut parts = Vec::new();
    loop {
        let mut header = [0; 5];
        output.read_exact(&mut header)?;
        let [kind, length @ ..] = header;
        let length = u32::from_le_bytes(length);
        if kind > MESSAGE_PART || length > LONGEST_ANSWER {
            return Err(ErrorKind::InvalidData.into());
        }
        let from = if kind == MESSAGE_PART { parts.len() } else { 0 };
        if from + length as usize > LONGEST_ANSWER as usize {
            return Err(ErrorKind::InvalidData.into());
        }
        if kind == MESSAGE_PART {
            parts.resize(from + length as usize, 0);
            output.read_exact(&mut parts[from..])?;
            let whole_characters = parts.utf8_chunks().next().map_or("", |chunk| chunk.valid());
            so_far(whole_characters);
            continue;
        }
        let mut body = vec![0; length as usize];
        output.read_exact(&mut body)?;
        return Ok((kind == MESSAGE_DONE).then_some(body));
    }
}

impl Engine for EngineProcess {
    fn load(&mut self, limit: &Limit) -> Result<(), Unavailable> {
        let model = self.models.join(CAPTION_MODEL);
        if !model.is_file() {
            return Err(Unavailable::NoModel);
        }
        if self.helper.is_none() {
            let loaded = Helper::start(&self.program, &model).and_then(|helper| {
                helper.within(limit, |_, output| read_answer(output, &mut |_| {}))
            });
            self.helper = loaded.ok().map(|(helper, _)| helper);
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
        let helper = self.helper.take().ok_or(Failure::Lost)?;
        let (helper, answer) = helper
            .within(limit, |input, output| {
                write_request(input, system, user)?;
                read_answer(output, so_far)
            })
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
