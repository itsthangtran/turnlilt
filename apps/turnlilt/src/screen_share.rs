//! Turns "something captures the screen now" into shares that start and end, for the rules of the
//! core. It does not know who captures what.

use std::time::{Duration, Instant};

use turnlilt_core::PanelEvent;

/// How often the app asks macOS during a meeting.
pub const ASK_EVERY: Duration = Duration::from_millis(100);

/// A share that stops for less than this has not ended, so the panel does not come and go.
pub const ENDS_AFTER: Duration = Duration::from_secs(2);

#[derive(Debug, Default)]
pub struct ScreenShare {
    count: u64,
    current: Option<String>,
    quiet_since: Option<Instant>,
}

impl ScreenShare {
    /// What to tell the core, in this order. A capture that starts again is a new share, which needs
    /// a new answer, and it starts before the old one ends, so nothing shows between them.
    pub fn follow(
        &mut self,
        captured: bool,
        ends_after: Duration,
        now: Instant,
    ) -> Vec<PanelEvent> {
        let mut events = Vec::new();
        if captured {
            if self.quiet_since.take().is_some() || self.current.is_none() {
                self.count += 1;
                let share = format!("screen-{}", self.count);
                let old = self.current.replace(share.clone());
                events.push(PanelEvent::SharingStarted { share });
                events.extend(old.map(|share| PanelEvent::SharingEnded { share }));
            }
        } else if self.current.is_some() {
            let since = *self.quiet_since.get_or_insert(now);
            if now.saturating_duration_since(since) >= ends_after {
                self.quiet_since = None;
                let old = self.current.take();
                events.extend(old.map(|share| PanelEvent::SharingEnded { share }));
            }
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn started(number: u64) -> PanelEvent {
        let share = format!("screen-{number}");
        PanelEvent::SharingStarted { share }
    }

    fn ended(number: u64) -> PanelEvent {
        let share = format!("screen-{number}");
        PanelEvent::SharingEnded { share }
    }

    #[test]
    fn a_short_stop_is_a_new_share_and_only_quiet_ends_the_last_one() {
        let (mut share, start) = (ScreenShare::default(), Instant::now());
        let mut at = |captured, millis| {
            let now = start + Duration::from_millis(millis);
            share.follow(captured, ENDS_AFTER, now)
        };
        assert_eq!(at(false, 0), []);
        assert_eq!(at(true, 100), [started(1)]);
        assert_eq!(at(true, 200), []);
        assert_eq!(at(false, 300), []);
        assert_eq!(at(false, 2200), []);
        assert_eq!(at(true, 2250), [started(2), ended(1)]);
        assert_eq!(at(false, 2300), []);
        assert_eq!(at(false, 4299), []);
        assert_eq!(at(false, 4300), [ended(2)]);
        assert_eq!(at(false, 9000), []);
        assert_eq!(at(true, 9100), [started(3)]);
    }

    #[test]
    fn without_a_meeting_it_ends_at_once() {
        let (mut share, now) = (ScreenShare::default(), Instant::now());
        assert_eq!(share.follow(true, Duration::ZERO, now), [started(1)]);
        assert_eq!(share.follow(false, Duration::ZERO, now), [ended(1)]);
    }
}
