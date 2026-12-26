//! Meetings in real time through the core, with made-up devices that call the capture callback.
//! Opens no device and shows no prompt.
#![cfg(target_os = "macos")]

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use tempfile::TempDir;
use turnlilt_capture_macos::{Report, Script, now, synthetic};
use turnlilt_core::audio::CaptureInput;
use turnlilt_core::session::{
    InputState, Inputs, MeetingSetup, Outcome, OutcomeKind, Phase, Source,
};
use turnlilt_core::{Core, KeepAudio, Platform, State};

const HEADER: u64 = 68;

struct MadeUp {
    microphone: Script,
    system_audio: Script,
}

impl Platform for MadeUp {
    fn input(&self, source: Source, report: Report) -> Box<dyn CaptureInput> {
        let script = match source {
            Source::Microphone => &self.microphone,
            Source::SystemAudio => &self.system_audio,
        };
        synthetic(script.clone(), report)
    }

    fn now(&self) -> u64 {
        now()
    }
}

fn until(core: &Core, what: &str, reached: impl Fn(&State) -> bool) -> Arc<State> {
    let limit = Instant::now() + Duration::from_secs(30);
    loop {
        let state = core.state();
        if reached(&state) {
            return state;
        }
        assert!(Instant::now() < limit, "never {what}: {state:?}");
        thread::sleep(Duration::from_millis(1));
    }
}

fn record(profile: &Path, platform: MadeUp) -> Core {
    let core = Core::open_with(profile, Arc::new(platform)).unwrap();
    core.set_keep_audio("keep", KeepAudio::Days7).unwrap();
    core.start_meeting(MeetingSetup {
        title: "Weekly Sync".into(),
        inputs: Inputs::Both,
    });
    until(&core, "recording", |s| s.meeting.phase == Phase::Recording);
    core
}

fn stop(core: &Core) -> Outcome {
    core.stop_meeting();
    let state = until(core, "finished", |s| s.meeting.phase == Phase::Idle);
    assert!(!state.meeting.indicator);
    state.meeting.outcome.clone().unwrap()
}

/// How long the kept audio of this source plays.
fn kept(profile: &Path, source: &str, rate: u32) -> Duration {
    let files = fs::read_dir(profile.join("media")).unwrap();
    let mut files = files.map(|file| file.unwrap());
    let ends = format!("-{source}.caf");
    let file = files
        .find(|file| file.file_name().to_str().unwrap().ends_with(&ends))
        .unwrap();
    let frames = (file.metadata().unwrap().len() - HEADER) / 2;
    Duration::from_nanos(frames * 1_000_000_000 / u64::from(rate))
}

#[test]
fn two_devices_with_different_rates_record_in_real_time_and_save() {
    let profile = TempDir::new().unwrap();
    let microphone = Script::default();
    let system_audio = Script {
        rate: 44_100,
        frames_per_callback: 480,
        ..Script::default()
    };
    let rates = [microphone.rate, system_audio.rate];
    let core = record(
        profile.path(),
        MadeUp {
            microphone,
            system_audio,
        },
    );
    thread::sleep(Duration::from_millis(2_300));
    let outcome = stop(&core);
    // All audio is there, but this core has no speech engine.
    assert_eq!(outcome.kind, OutcomeKind::WordsMissing);
    drop(core);
    assert!(outcome.length > Duration::from_secs(2), "{outcome:?}");
    let [microphone, system_audio] = [
        kept(profile.path(), "mic", rates[0]),
        kept(profile.path(), "system", rates[1]),
    ];
    // A busy Mac calls back late, and what comes after Stop does not count. So only the longest track
    // reaches the length. The core's own tests check the times exactly.
    let buffer = Duration::from_millis(25);
    for kept in [microphone, system_audio] {
        assert!(kept > Duration::from_secs(2), "{outcome:?} {kept:?}");
        assert!(kept < outcome.length + buffer, "{outcome:?} {kept:?}");
    }
}

#[test]
fn an_unplugged_device_is_shown_while_the_other_one_records() {
    let profile = TempDir::new().unwrap();
    let microphone = Script {
        unplug_after: Some(24_000),
        ..Script::default()
    };
    let system_audio = Script::default();
    let core = record(
        profile.path(),
        MadeUp {
            microphone,
            system_audio,
        },
    );
    until(&core, "lost", |s| {
        s.meeting.inputs[0].state == InputState::Lost
    });
    thread::sleep(Duration::from_secs(1));
    assert_eq!(stop(&core).kind, OutcomeKind::WordsMissing);
    drop(core);
    let [microphone, system_audio] =
        ["mic", "system"].map(|source| kept(profile.path(), source, 48_000));
    assert!(microphone < Duration::from_millis(550), "{microphone:?}");
    assert!(system_audio > microphone + Duration::from_millis(800));
}
