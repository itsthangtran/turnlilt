//! Loads the models from the folder in its only argument and reports that with an empty answer. Then
//! it answers requests on standard input until the app closes it. Opens no device, writes no meeting
//! content to a file and has no network code. The app starts it without environment variables,
//! because some of them make the runtime write what it hears and recognizes.

#[cfg(target_os = "macos")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::{env, io};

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

    transcribe_cpp::disable_logging();
    let models = PathBuf::from(env::args_os().nth(1).ok_or("usage: <model folder>")?);
    let voice = Model::load(models.join(VOICE_MODEL))?;
    let mut detectors: HashMap<u32, VadSession> = HashMap::new();
    let mut session = Model::load(models.join(SPEECH_MODEL))?.session()?;
    // The first run compiles code for the GPU. Better now than in the first sentence.
    transcribe(&mut session, &[0.0; RATE as usize], None)?;

    let (mut input, mut output) = (io::stdin().lock(), io::stdout().lock());
    protocol::write_answer(&mut output, Some(&[]))?;
    while let Some(request) = protocol::read_request(&mut input)? {
        let answer = match request {
            Request::Detect {
                detector,
                fresh,
                audio,
            } => {
                if fresh {
                    detectors.insert(detector, voice.vad_session()?);
                }
                // Without its history, after a restart, the detector starts again.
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
                        let times = transcript.words.iter();
                        protocol::words(&Words {
                            // Without the time of one word, those of the others mean nothing.
                            times: times
                                .map(|word| Some((ms(word.t0_ms)?, ms(word.t1_ms)?)))
                                .collect::<Option<_>>()
                                .unwrap_or_default(),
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
    // Turnlilt ships for macOS only, so other systems build no model runtime.
    std::process::exit(1);
}
