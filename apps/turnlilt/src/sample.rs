//! Made-up meetings and sharing signals for trying and testing. The meetings go through the real
//! core with made-up sound. Runs only with `--sample-meeting` and a separate profile.

use turnlilt_core::PanelEvent;
use turnlilt_core::session::{Destination, Inputs, MeetingSetup, SwitchKind};

use crate::sample_speech::Outage;

/// Chosen in the menu that stands in for a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleAction {
    StartSharing,
    EndSharing,
    /// For checks behind the lock screen, where nothing can answer the question.
    SwitchWithoutAsking,
    BreakTranscript,
    RepairTranscript,
    BreakTranslation,
    RepairTranslation,
}

/// Which made-up engines are out of order.
#[derive(Debug, Clone, Default)]
pub struct Outages {
    pub speech: Outage,
    pub translation: Outage,
}

const TITLES: [&str; 2] = ["Weekly Sync", "Design Review"];

fn meeting(title: &str) -> MeetingSetup {
    MeetingSetup {
        title: title.into(),
        inputs: Inputs::Both,
    }
}

/// The sample meeting that Start begins.
pub fn setup() -> MeetingSetup {
    meeting(TITLES[0])
}

/// The other made-up meeting, which stands in for one that the calendar would offer.
pub fn destination(current: Option<&str>) -> Destination {
    let other = TITLES.iter().find(|title| Some(**title) != current);
    Destination {
        kind: SwitchKind::Meeting,
        setup: meeting(other.unwrap_or(&TITLES[0])),
    }
}

#[derive(Debug, Default)]
pub struct SampleMeeting {
    pub outages: Outages,
    shares: Vec<String>,
    last_share: u32,
}

impl SampleMeeting {
    pub fn start_sharing(&mut self) -> PanelEvent {
        self.last_share += 1;
        let share = format!("share-{}", self.last_share);
        self.shares.push(share.clone());
        PanelEvent::SharingStarted { share }
    }

    pub fn is_sharing(&self) -> bool {
        !self.shares.is_empty()
    }

    pub fn end_sharing(&mut self) -> Option<PanelEvent> {
        let share = self.shares.pop()?;
        Some(PanelEvent::SharingEnded { share })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_overlap_and_end_one_by_one() {
        let mut sample = SampleMeeting::default();
        let started = |id: &str| PanelEvent::SharingStarted { share: id.into() };
        let ended = |id: &str| Some(PanelEvent::SharingEnded { share: id.into() });
        assert_eq!(sample.start_sharing(), started("share-1"));
        assert_eq!(sample.start_sharing(), started("share-2"));
        assert_eq!(sample.end_sharing(), ended("share-2"));
        assert_eq!(sample.end_sharing(), ended("share-1"));
        assert_eq!(sample.end_sharing(), None);
    }

    #[test]
    fn a_switch_leads_to_the_other_meeting() {
        let to = |current| destination(current).setup.title;
        assert_eq!(to(Some("Weekly Sync")).as_str(), "Design Review");
        assert_eq!(to(Some("Design Review")).as_str(), "Weekly Sync");
        assert_eq!(to(None).as_str(), "Weekly Sync");
    }
}
