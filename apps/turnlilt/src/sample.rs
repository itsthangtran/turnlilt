//! A made-up meeting for trying and testing the panel. It records nothing, detects nothing and
//! runs only with `--sample-meeting` and a separate profile.

use turnlilt_core::{PanelEvent, Presentation};

use crate::reply::Reply;

/// Chosen in the menu that stands in for a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleAction {
    NextReply,
    StartSharing,
    EndSharing,
    SwitchMeeting,
    StartMeeting,
}

#[derive(Debug, Default)]
pub struct SampleMeeting {
    /// The index of the next reply.
    next: usize,
    meetings: u32,
    shares: Vec<String>,
    last_share: u32,
}

impl SampleMeeting {
    /// What a real meeting would report: a new reply, then an event.
    pub fn act(
        &mut self,
        action: SampleAction,
        presentation: Presentation,
    ) -> (Option<Reply>, Option<PanelEvent>) {
        let in_meeting = presentation != Presentation::NoMeeting;
        match action {
            SampleAction::NextReply => (Some(self.next_reply()), None),
            SampleAction::StartMeeting if !in_meeting => {
                self.meetings += 1;
                self.next = 0;
                let meeting = self.meeting();
                (
                    Some(self.next_reply()),
                    Some(PanelEvent::MeetingStarted { meeting }),
                )
            }
            SampleAction::SwitchMeeting if in_meeting => {
                let from = self.meeting();
                self.meetings += 1;
                let to = self.meeting();
                (None, Some(PanelEvent::MeetingSwitched { from, to }))
            }
            SampleAction::StartMeeting | SampleAction::SwitchMeeting => (None, None),
            SampleAction::StartSharing => {
                self.last_share += 1;
                let share = format!("share-{}", self.last_share);
                self.shares.push(share.clone());
                (None, Some(PanelEvent::SharingStarted { share }))
            }
            SampleAction::EndSharing => {
                let share = self.shares.pop();
                (None, share.map(|share| PanelEvent::SharingEnded { share }))
            }
        }
    }

    pub fn stop(&self) -> PanelEvent {
        PanelEvent::MeetingEnded {
            meeting: self.meeting(),
        }
    }

    fn meeting(&self) -> String {
        format!("sample-{}", self.meetings)
    }

    fn next_reply(&mut self) -> Reply {
        let mut replies = replies();
        let shown = self.next;
        self.next = (shown + 1) % replies.len();
        std::mem::take(&mut replies[shown])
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
    use Presentation::{NoMeeting, Visible};

    #[test]
    fn every_start_is_a_new_meeting_and_shows_the_first_reply() {
        let mut sample = SampleMeeting::default();
        let started = |id: &str| Some(PanelEvent::MeetingStarted { meeting: id.into() });
        let first = sample.act(SampleAction::StartMeeting, NoMeeting);
        assert_eq!(first, (Some(Reply::listening()), started("sample-1")));
        assert_eq!(
            sample.act(SampleAction::StartMeeting, Visible),
            (None, None)
        );
        sample.act(SampleAction::NextReply, Visible);
        let stopped = PanelEvent::MeetingEnded {
            meeting: "sample-1".into(),
        };
        assert_eq!(sample.stop(), stopped);
        let second = sample.act(SampleAction::StartMeeting, NoMeeting);
        assert_eq!(second, (Some(Reply::listening()), started("sample-2")));
    }

    #[test]
    fn replies_repeat_after_the_last_one() {
        let mut sample = SampleMeeting::default();
        let seen: Vec<_> = (0..5)
            .filter_map(|_| sample.act(SampleAction::NextReply, Visible).0)
            .collect();
        assert_eq!(seen[..4], replies());
        assert_eq!(seen[4], seen[0]);
    }

    #[test]
    fn shares_overlap_and_end_one_by_one() {
        let mut sample = SampleMeeting::default();
        let mut share = |action| sample.act(action, Visible).1;
        let started = |id: &str| Some(PanelEvent::SharingStarted { share: id.into() });
        let ended = |id: &str| Some(PanelEvent::SharingEnded { share: id.into() });
        assert_eq!(share(SampleAction::StartSharing), started("share-1"));
        assert_eq!(share(SampleAction::StartSharing), started("share-2"));
        assert_eq!(share(SampleAction::EndSharing), ended("share-2"));
        assert_eq!(share(SampleAction::EndSharing), ended("share-1"));
        assert_eq!(share(SampleAction::EndSharing), None);
    }
}
