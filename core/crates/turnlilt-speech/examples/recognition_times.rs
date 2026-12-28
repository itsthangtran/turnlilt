//! How long the engine takes for audio of different lengths. Uses no audio device.
//!
//!     cargo run --release -p turnlilt-speech --example recognition_times -- <engine> <models> <file.wav>
//!
//! Prints one line per call: the seconds of audio, the seconds it took and the letters it found.

mod wav;

use std::error::Error;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use std::{env, thread};

use turnlilt_speech::{Deadline, Engine, EngineProcess, Limit, RATE};

const LENGTHS: [usize; 8] = [1, 2, 3, 4, 6, 8, 11, 15];
const ROUNDS: usize = 12;

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let [engine, models, file] = arguments.as_slice() else {
        return Err("usage: recognition_times <engine> <models> <file.wav>".into());
    };
    let (rate, samples) = wav::read(file)?;
    if rate != RATE {
        return Err("the recording needs 16 kHz".into());
    }
    let within = |seconds| {
        let end = Instant::now() + Duration::from_secs(seconds);
        Limit::new(end, Deadline::default())
    };
    let mut engine = EngineProcess::new(PathBuf::from(engine), PathBuf::from(models));
    if !engine.load(&within(60)) {
        return Err("the engine does not work".into());
    }
    for round in 0..ROUNDS {
        for length in LENGTHS {
            let from = (round * 17 * RATE as usize) % (samples.len() - 15 * RATE as usize);
            let audio = &samples[from..from + length * RATE as usize];
            let began = Instant::now();
            let words = engine.transcribe(audio, Some("en"), &within(9));
            let took = began.elapsed().as_secs_f64();
            let letters = words.map_or(0, |words| words.text.as_str().len());
            println!("{length}\t{took:.4}\t{letters}");
            // The engine rests between two texts of a meeting too.
            thread::sleep(Duration::from_millis(300));
        }
    }
    Ok(())
}
