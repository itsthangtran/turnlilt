//! Made-up replies, meetings and sharing signals for trying and testing. The meetings go through the
//! real core with made-up sound. Runs only with `--sample-meeting` and a separate profile.

use turnlilt_core::PanelEvent;
use turnlilt_core::session::{Destination, Generation, Inputs, MeetingSetup, SwitchKind};

use crate::reply::Reply;
use crate::sample_speech::Outage;

/// Chosen in the menu that stands in for a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleAction {
    NextReply,
    StartSharing,
    EndSharing,
    /// For checks behind the lock screen, where nothing can answer the question.
    SwitchWithoutAsking,
    BreakTranscript,
    RepairTranscript,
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
    pub outage: Outage,
    /// The index of the next reply.
    next: usize,
    meeting: Option<Generation>,
    shares: Vec<String>,
    last_share: u32,
}

impl SampleMeeting {
    /// Every meeting starts with the first reply. Returns it when another meeting is on.
    pub fn follow(&mut self, meeting: Generation) -> Option<Reply> {
        if self.meeting.replace(meeting) == Some(meeting) {
            return None;
        }
        self.next = 0;
        Some(self.next_reply())
    }

    pub fn next_reply(&mut self) -> Reply {
        let mut replies = replies();
        let shown = self.next;
        self.next = (shown + 1) % replies.len();
        std::mem::take(&mut replies[shown])
    }

    pub fn start_sharing(&mut self) -> PanelEvent {
        self.last_share += 1;
        let share = format!("share-{}", self.last_share);
        self.shares.push(share.clone());
        PanelEvent::SharingStarted { share }
    }

    pub fn end_sharing(&mut self) -> Option<PanelEvent> {
        let share = self.shares.pop()?;
        Some(PanelEvent::SharingEnded { share })
    }
}

/// One to three sentences, at every size the panel can take.
pub fn replies() -> [Reply; 4] {
    [
        Reply::listening(),
        Reply::new(
            "Sample · QA sign-off",
            &[&["I’d like to check the error rates first."]],
        ),
        Reply::new(
            "Sample · rollout plan",
            &[
                &["I see the risk with a full rollout."],
                &["Could we start at 10%", "and watch errors for a day?"],
                &["If QA approves,", "we expand on Thursday."],
            ],
        ),
        Reply::new(
            "Sample · orders-v2 release",
            &[
                &["Let’s start with 10%, as planned, because the rollback is still untested."],
                &[
                    "If something goes wrong with orders-v2, fewer users are affected and p95 stays under 250 ms.",
                ],
                &[
                    "We can expand once Nguyễn Thị Phương Thảo confirms that QA approves the release.",
                ],
            ],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_meeting_starts_with_the_first_reply() {
        let mut sample = SampleMeeting::default();
        assert_eq!(sample.follow(Generation(1)), Some(Reply::listening()));
        assert_eq!(sample.next_reply(), replies()[1]);
        assert_eq!(sample.follow(Generation(1)), None, "the same meeting");
        assert_eq!(sample.next_reply(), replies()[2]);
        assert_eq!(sample.follow(Generation(2)), Some(Reply::listening()));
    }

    #[test]
    fn replies_repeat_after_the_last_one() {
        let mut sample = SampleMeeting::default();
        let seen: Vec<_> = (0..5).map(|_| sample.next_reply()).collect();
        assert_eq!(seen[..4], replies());
        assert_eq!(seen[4], seen[0]);
    }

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
