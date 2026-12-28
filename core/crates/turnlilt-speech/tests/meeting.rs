//! Whole meetings with the real [`SpeechWorker`](turnlilt_speech::SpeechWorker) and a made-up engine.

mod mac;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use mac::{Meeting, seconds};
use turnlilt_core::notes::SessionState;
use turnlilt_core::session::{OutcomeKind, Phase, Source};
use turnlilt_speech::{DETECTOR_FRAME, Engine, Failure, Limit, Words};

const MIC: Source = Source::Microphone;
const SYSTEM: Source = Source::SystemAudio;
const RATE: u32 = 48_000;

/// Loud audio is speech, and the text of a segment is its length in tenths of a second.
struct Loud;

impl Engine for Loud {
    fn load(&mut self, _: &Limit) -> bool {
        true
    }

    fn detect(&mut self, _: u32, _: bool, audio: &[f32], _: &Limit) -> Result<Vec<f32>, Failure> {
        let frames = audio.as_chunks::<DETECTOR_FRAME>().0;
        let loud = |frame: &[f32; DETECTOR_FRAME]| frame.iter().any(|x| x.abs() > 0.1);
        Ok(frames
            .iter()
            .map(|f| f32::from(u8::from(loud(f))))
            .collect())
    }

    fn transcribe(&mut self, audio: &[f32], _: Option<&str>, _: &Limit) -> Result<Words, Failure> {
        let tenths = audio.len() / 1600;
        Ok(Words {
            text: format!("{tenths} tenths").into(),
            language: Some("en".into()),
            times: Vec::new(),
        })
    }

    fn release(&mut self) {}
}

fn profile(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn tone(tenths: usize) -> Vec<f32> {
    (0..tenths * RATE as usize / 10)
        .map(|i| 0.5 * (i as f32 * 0.05).sin())
        .collect()
}

fn silence(tenths: usize) -> Vec<f32> {
    vec![0.0; tenths * RATE as usize / 10]
}

#[test]
fn a_meeting_shows_its_words_while_it_records_and_stores_the_last_ones_at_stop() {
    let meeting = Meeting::open(&profile("meeting"), RATE, Loud);
    for _ in 0..2 {
        meeting.start();
        let mut at = 0;
        meeting.play(&mut at, &tone(10), &silence(10));
        meeting.play(&mut at, &silence(10), &silence(10));
        let state = meeting.until("a final", |s| {
            let transcript = s.transcript.as_ref();
            transcript.is_some_and(|t| t.segments.iter().any(|segment| segment.is_final))
        });
        assert_eq!(state.meeting.phase, Phase::Recording);
        let shown = state.transcript.clone().unwrap();

        // Stop in the middle of a sentence of the others.
        meeting.play(&mut at, &silence(8), &tone(8));
        let (kind, took, stored, transcript) = meeting.stop();
        assert_eq!(kind, OutcomeKind::Saved);
        assert_eq!(stored, SessionState::Saved);
        assert!(took < Duration::from_secs(5), "{took:?}");
        assert_eq!(transcript.gaps, []);
        let [mine, theirs] = &transcript.segments[..] else {
            panic!("{transcript:?}");
        };
        assert_eq!((mine.source, theirs.source), (MIC, SYSTEM));
        assert!(mine.is_final && theirs.is_final);
        // How it ended is not stored.
        let mut live = shown.segments[0].clone();
        assert!(live.at_pause, "it ended in quiet");
        live.at_pause = false;
        assert_eq!(mine, &live);
        // Each segment lies where it was spoken, and the last one reaches the end.
        assert!(seconds(mine.start_ns) < 0.5, "{mine:?}");
        assert!(seconds(theirs.start_ns) > 1.5, "{theirs:?}");
        let end = at as u64;
        assert!(end - theirs.end_frame < u64::from(RATE) / 10, "{theirs:?}");
    }
}
