//! What the device session needs beyond the app: a tap that hears only one process, and a tone for
//! that process to play. Behind a feature, so that the app cannot use it.

use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use objc2_core_audio::{AudioDeviceIOProcID, AudioObjectID};
use turnlilt_core::audio::CaptureInput;

use crate::Report;
use crate::callback::{Registration, SIGNAL_LEVEL_BITS};
use crate::device::{Device, Hal, Kind};
use crate::input::Input;
use crate::system::System;

mod live;
pub use live::{CallerGone, Checked, Heard, Recording, Watch, follow};

/// Like [`crate::system_audio`], but it records only the process `pid`.
pub fn system_audio_of(pid: u32, report: Report) -> Box<dyn CaptureInput> {
    let system = System {
        only_process: Some(pid),
    };
    Box::new(Input::start(Device::new(system, Kind::SystemAudio), report))
}

/// The same without the check, to see what macOS delivers when access is off. Only `open` it.
pub fn unchecked_system_audio_of(pid: u32, report: Report) -> Box<dyn CaptureInput> {
    let system = System {
        only_process: Some(pid),
    };
    Box::new(Input::start(Device::unchecked(system), report))
}

/// Plays a tone through the default output and follows it when it changes, like most apps.
#[derive(Default)]
pub struct Tone {
    playing: Option<(AudioObjectID, AudioDeviceIOProcID, Registration)>,
}

impl Tone {
    /// The ID of the output that plays, or 0.
    pub fn output(&self) -> u32 {
        self.playing.as_ref().map_or(0, |(device, ..)| *device)
    }

    /// `level` is the amplitude. With 0 the output runs without sound, and `None` stops it. Call it
    /// again at least once per second. False when the output does not play.
    pub fn play(&mut self, level: Option<f32>) -> bool {
        let system = System::default();
        SIGNAL_LEVEL_BITS.store(level.unwrap_or_default().to_bits(), Ordering::Relaxed);
        let output = level.and_then(|_| system.default_output());
        if self.playing.as_ref().map(|(device, ..)| *device) == output {
            return output.is_some() || level.is_none();
        }
        if let Some((device, callback, _input)) = self.playing.take() {
            let _ = system.stop(device, callback);
            let _ = system.destroy_callback(device, callback);
        }
        let Some(output) = output else {
            return level.is_none();
        };
        let Some(input) = Registration::listener() else {
            return false;
        };
        let Ok(callback) = system.create_signal(output, &input) else {
            return false;
        };
        if system.start(output, callback).is_err() {
            let _ = system.destroy_callback(output, callback);
            return false;
        }
        self.playing = Some((output, callback, input));
        true
    }
}

impl Drop for Tone {
    fn drop(&mut self) {
        const LONGER_THAN_THE_LAST_BUFFER: Duration = Duration::from_millis(50);
        self.play(None);
        thread::sleep(LONGER_THAN_THE_LAST_BUFFER);
    }
}
