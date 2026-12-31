#[cfg(target_os = "macos")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::collections::HashMap;
    use std::os::unix::process::CommandExt;
    use std::path::PathBuf;
    use std::process::{self, Command};
    use std::sync::mpsc::{self, Receiver};
    use std::{env, io, thread};

    use transcribe_cpp::{Error, Model, RunOptions, Session, Transcript, VadSession};
    use turnlilt_speech::protocol::{self, Request};
    use turnlilt_speech::{RATE, SPEECH_MODEL, VOICE_MODEL, Words};

    fn transcribe(
        session: &mut Session,
        audio: &[f32],
        language: Option<String>,
    ) -> Result<Transcript, Error> {
        let options = RunOptions {
            language,
            ..RunOptions::default()
        };
        match session.run(audio, &options) {
            Err(Error::InputTooShort(_)) => Ok(Transcript::default()),
            result => result,
        }
    }

    fn requests_while_the_app_lives() -> io::Result<Receiver<Request<'static>>> {
        let (request, requests) = mpsc::channel();
        thread::Builder::new().spawn(move || {
            let mut input = io::stdin().lock();
            while let Ok(Some(next)) = protocol::read_request(&mut input) {
                if request.send(next).is_err() {
                    return;
                }
            }
            end_at_once();
        })?;
        Ok(requests)
    }

    // Forced by ggml: an exit runs its destructors, which abort while a model is loaded. Another
    // program in the place of this one runs none.
    fn end_at_once() -> ! {
        let _failed = Command::new("/usr/bin/true").exec();
        process::exit(1)
    }

    fn compile_code_for_the_gpu(session: &mut Session) -> Result<(), Error> {
        transcribe(session, &[0.0; RATE as usize], None).map(drop)
    }

    let requests = requests_while_the_app_lives()?;
    transcribe_cpp::disable_logging();
    let models = PathBuf::from(env::args_os().nth(1).ok_or("usage: <model folder>")?);
    let voice = Model::load(models.join(VOICE_MODEL))?;
    let mut detectors: HashMap<u32, VadSession> = HashMap::new();
    let mut session = Model::load(models.join(SPEECH_MODEL))?.session()?;
    compile_code_for_the_gpu(&mut session)?;

    let mut output = io::stdout().lock();
    protocol::write_answer(&mut output, Some(&[]))?;
    for request in requests {
        let answer = match request {
            Request::Detect {
                detector,
                fresh,
                audio,
            } => {
                if fresh {
                    detectors.insert(detector, voice.vad_session()?);
                }
                let detector = match detectors.entry(detector) {
                    std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        entry.insert(voice.vad_session()?)
                    }
                };
                (detector.stream_feed(&audio).ok()).map(|result| protocol::bytes(&result.probs))
            }
            Request::Transcribe { language, audio } => {
                let language = (!language.is_empty()).then(|| language.into_owned());
                transcribe(&mut session, &audio, language)
                    .ok()
                    .map(|transcript| {
                        let ms = |time: i64| u32::try_from(time).ok();
                        let words = transcript.words.iter();
                        let times_of_all_words = words
                            .map(|word| Some((ms(word.t0_ms)?, ms(word.t1_ms)?)))
                            .collect::<Option<_>>();
                        protocol::words(&Words {
                            times: times_of_all_words.unwrap_or_default(),
                            text: transcript.text.into(),
                            language: transcript.language,
                        })
                    })
            }
        };
        protocol::write_answer(&mut output, answer.as_deref())?;
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn main() {
    const NO_MODEL_RUNTIME_ON_THIS_SYSTEM: i32 = 1;
    std::process::exit(NO_MODEL_RUNTIME_ON_THIS_SYSTEM);
}
