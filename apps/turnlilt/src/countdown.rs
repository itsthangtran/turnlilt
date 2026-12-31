//! Closes the Saved line after ten seconds in which the user could see it and did nothing with it.

use std::time::{Duration, Instant};

const LENGTH: Duration = Duration::from_secs(10);

/// Counts only while it runs. `Instant` stands still while the Mac sleeps.
#[derive(Debug, Default)]
pub struct Countdown {
    revision: Option<u64>,
    counted_before_pause: Duration,
    since: Option<Instant>,
}

impl Countdown {
    /// `saved` is the revision of the saved meeting on the screen. Another one starts anew.
    /// Returns when the count ends, unless it is paused.
    pub fn update(&mut self, saved: Option<u64>, paused: bool, now: Instant) -> Option<Duration> {
        if saved != self.revision {
            *self = Self {
                revision: saved,
                ..Self::default()
            };
        }
        if let Some(since) = self.since.take() {
            self.counted_before_pause += now.duration_since(since);
        }
        if saved.is_none() || paused {
            return None;
        }
        self.since = Some(now);
        Some(LENGTH.saturating_sub(self.counted_before_pause))
    }

    /// The revision to acknowledge, once the count has ended.
    pub fn ended(&self, now: Instant) -> Option<u64> {
        let running = now.duration_since(self.since?);
        self.revision
            .filter(|_| self.counted_before_pause + running >= LENGTH)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn seconds(count: u64) -> Duration {
        Duration::from_secs(count)
    }

    #[test]
    fn only_the_time_without_attention_counts() {
        let start = Instant::now();
        let mut countdown = Countdown::default();
        assert_eq!(countdown.update(Some(4), false, start), Some(seconds(10)));
        assert_eq!(countdown.update(Some(4), true, start + seconds(6)), None);
        let back = start + seconds(60);
        assert_eq!(countdown.ended(back), None, "the pointer was on the panel");
        assert_eq!(countdown.update(Some(4), false, back), Some(seconds(4)));
        assert_eq!(countdown.ended(back + seconds(3)), None);
        assert_eq!(countdown.ended(back + seconds(4)), Some(4));
    }

    #[test]
    fn a_newer_state_starts_anew_and_nothing_saved_never_ends() {
        let start = Instant::now();
        let mut countdown = Countdown::default();
        countdown.update(Some(4), false, start);
        let later = start + seconds(9);
        assert_eq!(countdown.update(Some(7), false, later), Some(seconds(10)));
        assert_eq!(countdown.ended(later + seconds(9)), None);
        assert_eq!(countdown.ended(later + seconds(10)), Some(7));
        assert_eq!(countdown.update(None, false, later), None);
        assert_eq!(countdown.ended(later + seconds(100)), None);
    }
}
