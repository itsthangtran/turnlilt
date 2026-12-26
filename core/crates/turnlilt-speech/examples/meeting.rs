//! Records one meeting through the core with the real engine. Plays two recordings at the speed of the
//! clock, one for each source. Uses no audio device.
//!
//!     cargo build --release -p turnlilt-speech --bins
//!     cargo run --release -p turnlilt-speech --example meeting -- <models> <mic.wav> <system.wav> <new folder>
//!
//! The files are 16-bit mono with the same rate. The folder gets the profile of this meeting.

#[path = "../tests/mac/mod.rs"]
mod mac;
mod wav;

use std::path::{Path, PathBuf};
use std::{env, error, fs};

use mac::{Meeting, seconds};
use turnlilt_speech::EngineProcess;

fn main() -> Result<(), Box<dyn error::Error>> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let [models, mic, system, folder] = arguments.as_slice() else {
        return Err("usage: meeting <models> <mic.wav> <system.wav> <new folder>".into());
    };
    let ((rate, mut mic), (other, mut system)) = (wav::read(mic)?, wav::read(system)?);
    if rate != other {
        return Err("both files need the same rate".into());
    }
    let length = mic.len().max(system.len());
    mic.resize(length, 0.0);
    system.resize(length, 0.0);

    // The example is one folder below the programs.
    let helper = env::current_exe()?.with_file_name("../turnlilt-speech-engine");
    fs::create_dir(folder)?;
    let engine = EngineProcess::new(helper, PathBuf::from(models));
    let meeting = Meeting::open(Path::new(folder), rate, engine);
    meeting.start();
    meeting.play(&mut 0, &mic, &system);
    let live = meeting.core.state().transcript.clone();
    let (kind, took, _, transcript) = meeting.stop();
    let shown = live.map_or(0, |live| live.segments.len());
    println!("{kind:?} {took:?} after Stop, {shown} segments shown before it");
    for segment in &transcript.segments {
        println!(
            "{:?} {:.1}-{:.1} s, final: {}, {}",
            segment.source,
            seconds(segment.start_ns),
            seconds(segment.end_ns),
            segment.is_final,
            segment.text.as_str()
        );
    }
    println!("gaps: {:?}", transcript.gaps);
    Ok(())
}
