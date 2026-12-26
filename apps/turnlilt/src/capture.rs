//! The inputs that the core opens.

use std::ops::Deref;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use turnlilt_capture_macos::{Report, Script};
use turnlilt_core::audio::CaptureInput;
use turnlilt_core::session::Source;
use turnlilt_core::{Core, CoreError, Platform};

use crate::launch::LaunchOptions;

/// Made-up sound for the sample meeting. It opens no device and needs no permission.
struct MadeUp;

impl Platform for MadeUp {
    fn input(&self, source: Source, report: Report) -> Box<dyn CaptureInput> {
        let tone = match source {
            Source::Microphone => 440.0,
            Source::SystemAudio => 330.0,
        };
        let script = Script {
            tone: Some(tone),
            ..Script::default()
        };
        turnlilt_capture_macos::synthetic(script, report)
    }

    fn now(&self) -> u64 {
        turnlilt_capture_macos::now()
    }
}

/// Only a sample meeting can record so far, and only made-up sound.
pub const fn can_capture(options: &LaunchOptions) -> bool {
    options.sample_meeting
}

/// The core of the open profile. It always quits before it is dropped, so that a recording ends as a
/// complete meeting, whatever ends the app.
pub struct OpenCore(Arc<Core>);

impl OpenCore {
    /// For what lives no longer than the app.
    pub fn share(&self) -> Arc<Core> {
        Arc::clone(&self.0)
    }
}

impl From<Core> for OpenCore {
    fn from(core: Core) -> Self {
        Self(Arc::new(core))
    }
}

impl Deref for OpenCore {
    type Target = Core;

    fn deref(&self) -> &Core {
        &self.0
    }
}

impl Drop for OpenCore {
    fn drop(&mut self) {
        self.quit();
        may_exit_within(self, LONGEST_END);
    }
}

/// The core closes its inputs and saves in less. The app ends without its word after that.
const LONGEST_END: Duration = Duration::from_secs(12);

fn may_exit_within(core: &Core, limit: Duration) -> bool {
    let (changed, changes) = mpsc::channel();
    let _subscription = core.on_change(move || {
        let _ = changed.send(());
    });
    let end = Instant::now() + limit;
    loop {
        if core.state().may_exit {
            return true;
        }
        let left = end.saturating_duration_since(Instant::now());
        if changes.recv_timeout(left).is_err() {
            return false;
        }
    }
}

/// Waits for the disk.
pub fn open_core(options: &LaunchOptions) -> Result<OpenCore, CoreError> {
    let core = if can_capture(options) {
        Core::open_with(&options.profile, Arc::new(MadeUp))
    } else {
        Core::open(&options.profile)
    };
    core.map(OpenCore::from)
}

#[cfg(test)]
mod tests {
    use turnlilt_core::State;
    use turnlilt_core::session::{OutcomeKind, Phase};

    use super::*;
    use crate::sample;

    #[test]
    fn the_end_of_the_app_does_not_wait_forever() {
        let profile = tempfile::tempdir().unwrap();
        let core = Core::open(profile.path()).unwrap();
        let limit = Duration::from_millis(50);
        assert!(!may_exit_within(&core, limit), "nobody told it to quit");
        core.quit();
        assert!(may_exit_within(&core, LONGEST_END));
    }

    #[test]
    fn a_sample_meeting_records_switches_and_is_saved() {
        let profile = tempfile::tempdir().unwrap();
        let options = LaunchOptions {
            profile: profile.path().to_owned(),
            sample_meeting: true,
        };
        let core = open_core(&options).unwrap();
        let (changed, changes) = mpsc::channel();
        let _subscription = core.on_change(move || {
            let _ = changed.send(());
        });
        let until = |reached: &dyn Fn(&State) -> bool| {
            while !reached(&core.state()) {
                let change = changes.recv_timeout(Duration::from_secs(20));
                change.unwrap_or_else(|_| panic!("stuck in {:?}", core.state().meeting));
            }
            core.state()
        };
        let records = |title: &str, state: &State| {
            let meeting = state.meeting.meeting.as_ref();
            state.meeting.phase == Phase::Recording
                && meeting.is_some_and(|meeting| meeting.title.as_str() == title)
        };

        core.start_meeting(sample::setup());
        let first = until(&|state| records("Weekly Sync", state));
        assert!(
            first.meeting.indicator,
            "an open input shows in the menu bar"
        );
        let to = sample::destination(Some("Weekly Sync"));
        core.switch_meeting(first.meeting.generation, to);
        until(&|state| records("Design Review", state));
        core.stop_meeting();
        let ended = until(&|state| state.meeting.outcome.is_some() && state.meeting.can_start);
        let outcome = ended.meeting.outcome.as_ref().unwrap();
        assert_eq!(outcome.title.as_str(), "Design Review");
        assert_eq!(outcome.kind, OutcomeKind::Saved);
        assert!(!ended.meeting.indicator);
    }
}
