//! Decides whether the live panel may be on screen (docs/lld.md, "Persistence and placement").
//! Nothing here is stored: manual Hide and a sharing exception both end with the process.

/// What a native client or the session coordinator reports. IDs are opaque.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelEvent {
    MeetingStarted {
        meeting: String,
    },
    /// A direct switch. Carries manual Hide, never a sharing exception.
    MeetingSwitched {
        from: String,
        to: String,
    },
    MeetingEnded {
        meeting: String,
    },
    SharingStarted {
        share: String,
    },
    SharingEnded {
        share: String,
    },
    Hide,
    Show,
    /// The answer to the warning that [`PanelState::warning`] asked for.
    ConfirmShow {
        warning: u64,
    },
    CancelShow {
        warning: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presentation {
    NoMeeting,
    HiddenByUser,
    HiddenForSharing,
    Visible,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelState {
    pub presentation: Presentation,
    /// Set while the user must confirm that others may see suggestions. A new value is a new
    /// question, and an answer to an older one is ignored.
    pub warning: Option<u64>,
    /// Increases with every change. Clients drop states older than the one shown.
    pub revision: u64,
}

/// One meeting under one unchanged set of shares.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Scope {
    meeting: String,
    sharing_event: u64,
}

#[derive(Debug, Default)]
pub(crate) struct Visibility {
    meeting: Option<String>,
    hidden_by_user: bool,
    /// Every share in progress. Two can overlap, and ending one must not reveal the panel.
    shares: Vec<String>,
    /// Identifies the current set of shares.
    sharing_event: u64,
    exception: Option<Scope>,
    warning: Option<(u64, Scope)>,
    last_warning: u64,
    revision: u64,
}

impl Visibility {
    pub(crate) fn state(&self) -> PanelState {
        PanelState {
            presentation: self.presentation(),
            warning: self.warning.as_ref().map(|(id, _)| *id),
            revision: self.revision,
        }
    }

    /// The first matching rule wins.
    fn presentation(&self) -> Presentation {
        if self.meeting.is_none() {
            Presentation::NoMeeting
        } else if self.hidden_by_user {
            Presentation::HiddenByUser
        } else if !self.shares.is_empty() && self.exception != self.scope() {
            Presentation::HiddenForSharing
        } else {
            Presentation::Visible
        }
    }

    fn scope(&self) -> Option<Scope> {
        self.meeting.clone().map(|meeting| Scope {
            meeting,
            sharing_event: self.sharing_event,
        })
    }

    pub(crate) fn apply(&mut self, event: PanelEvent) -> PanelState {
        if self.change(event) {
            self.revision += 1;
        }
        self.state()
    }

    /// Returns false for repeated, late or meaningless events, which change nothing.
    fn change(&mut self, event: PanelEvent) -> bool {
        match event {
            PanelEvent::MeetingStarted { meeting } => {
                if self.meeting.is_some() {
                    return false;
                }
                self.enter(Some(meeting));
                self.hidden_by_user = false;
            }
            PanelEvent::MeetingSwitched { from, to } => {
                if self.meeting.as_ref() != Some(&from) || from == to {
                    return false;
                }
                self.enter(Some(to));
            }
            PanelEvent::MeetingEnded { meeting } => {
                if self.meeting.as_ref() != Some(&meeting) {
                    return false;
                }
                self.enter(None);
                self.hidden_by_user = false;
            }
            PanelEvent::SharingStarted { share } => {
                if self.shares.contains(&share) {
                    return false;
                }
                self.shares.push(share);
                self.sharing_changed();
            }
            PanelEvent::SharingEnded { share } => {
                let Some(index) = self.shares.iter().position(|active| *active == share) else {
                    return false;
                };
                self.shares.remove(index);
                self.sharing_changed();
            }
            PanelEvent::Hide => {
                if self.meeting.is_none() || (self.hidden_by_user && self.warning.is_none()) {
                    return false;
                }
                self.hidden_by_user = true;
                self.withdraw_permission();
            }
            PanelEvent::Show => return self.show(),
            PanelEvent::ConfirmShow { warning } => {
                let scope = self.scope();
                match self.warning.take_if(|(id, _)| *id == warning) {
                    Some((_, asked)) if Some(&asked) == scope.as_ref() => {
                        self.hidden_by_user = false;
                        self.exception = scope;
                    }
                    _ => return false,
                }
            }
            // Leaves everything as it was before Show, including a manual Hide.
            PanelEvent::CancelShow { warning } => {
                return self.warning.take_if(|(id, _)| *id == warning).is_some();
            }
        }
        true
    }

    fn show(&mut self) -> bool {
        let Some(scope) = self.scope() else {
            return false;
        };
        if self.presentation() == Presentation::Visible || self.warning.is_some() {
            return false;
        }
        if self.shares.is_empty() {
            self.hidden_by_user = false;
        } else {
            self.last_warning += 1;
            self.warning = Some((self.last_warning, scope));
        }
        true
    }

    fn enter(&mut self, meeting: Option<String>) {
        self.meeting = meeting;
        self.withdraw_permission();
    }

    fn sharing_changed(&mut self) {
        self.sharing_event += 1;
        self.withdraw_permission();
    }

    fn withdraw_permission(&mut self) {
        self.exception = None;
        self.warning = None;
    }
}

#[cfg(test)]
mod tests {
    use super::Presentation::*;
    use super::*;

    fn start(meeting: &str) -> PanelEvent {
        PanelEvent::MeetingStarted {
            meeting: meeting.into(),
        }
    }
    fn end(meeting: &str) -> PanelEvent {
        PanelEvent::MeetingEnded {
            meeting: meeting.into(),
        }
    }
    fn switch(from: &str, to: &str) -> PanelEvent {
        PanelEvent::MeetingSwitched {
            from: from.into(),
            to: to.into(),
        }
    }
    fn share(share: &str) -> PanelEvent {
        PanelEvent::SharingStarted {
            share: share.into(),
        }
    }
    fn unshare(share: &str) -> PanelEvent {
        PanelEvent::SharingEnded {
            share: share.into(),
        }
    }

    /// Applies events in order and returns the last presentation.
    fn run(v: &mut Visibility, events: impl IntoIterator<Item = PanelEvent>) -> Presentation {
        for event in events {
            v.apply(event);
        }
        v.presentation()
    }

    /// Asks to show, and confirms the warning.
    fn confirm(v: &mut Visibility) -> Presentation {
        let warning = v.apply(PanelEvent::Show).warning.expect("a warning");
        v.apply(PanelEvent::ConfirmShow { warning }).presentation
    }

    #[test]
    fn nothing_shows_without_a_meeting() {
        let mut v = Visibility::default();
        assert_eq!(v.presentation(), NoMeeting);
        assert_eq!(run(&mut v, [PanelEvent::Show]), NoMeeting);
        // Hide while idle must not leak into the next meeting.
        assert_eq!(run(&mut v, [PanelEvent::Hide, start("a")]), Visible);
        assert_eq!(run(&mut v, [end("other")]), Visible);
        assert_eq!(run(&mut v, [end("a")]), NoMeeting);
    }

    #[test]
    fn only_show_clears_manual_hide() {
        let mut v = Visibility::default();
        run(&mut v, [start("a"), PanelEvent::Hide]);
        for event in [PanelEvent::Hide, share("s"), unshare("s"), switch("a", "b")] {
            assert_eq!(run(&mut v, [event.clone()]), HiddenByUser, "{event:?}");
        }
        assert_eq!(run(&mut v, [PanelEvent::Show]), Visible);
    }

    #[test]
    fn a_separate_later_start_does_not_inherit_manual_hide() {
        let mut v = Visibility::default();
        let events = [start("a"), PanelEvent::Hide, end("a"), start("b")];
        assert_eq!(run(&mut v, events), Visible);
    }

    #[test]
    fn sharing_hides_until_confirmed_and_returns_after_it_ends() {
        let mut v = Visibility::default();
        assert_eq!(run(&mut v, [start("a"), share("s")]), HiddenForSharing);
        let asked = v.apply(PanelEvent::Show);
        assert_eq!(asked.presentation, HiddenForSharing, "Show alone");
        let warning = asked.warning.unwrap();
        let cancelled = v.apply(PanelEvent::CancelShow { warning });
        assert_eq!(cancelled.presentation, HiddenForSharing);
        assert_eq!(cancelled.warning, None);
        assert_eq!(confirm(&mut v), Visible);
        assert_eq!(run(&mut v, [unshare("s")]), Visible);
    }

    #[test]
    fn sharing_that_began_before_the_meeting_hides_it() {
        let mut v = Visibility::default();
        assert_eq!(run(&mut v, [share("s"), start("a")]), HiddenForSharing);
        assert_eq!(run(&mut v, [unshare("s")]), Visible);
    }

    #[test]
    fn manual_hide_outranks_a_confirmed_exception() {
        let mut v = Visibility::default();
        run(&mut v, [start("a"), share("s")]);
        assert_eq!(confirm(&mut v), Visible);
        assert_eq!(run(&mut v, [PanelEvent::Hide]), HiddenByUser);
        let again = v.apply(PanelEvent::Show);
        assert!(again.warning.is_some(), "the exception is gone");
        assert_eq!(run(&mut v, [unshare("s")]), HiddenByUser);
    }

    #[test]
    fn cancelling_the_warning_keeps_manual_hide() {
        let mut v = Visibility::default();
        run(&mut v, [start("a"), PanelEvent::Hide, share("s")]);
        let warning = v.apply(PanelEvent::Show).warning.unwrap();
        let events = [PanelEvent::CancelShow { warning }, unshare("s")];
        assert_eq!(run(&mut v, events), HiddenByUser);
    }

    #[test]
    fn confirming_clears_manual_hide_for_this_share() {
        let mut v = Visibility::default();
        run(&mut v, [start("a"), PanelEvent::Hide, share("s")]);
        assert_eq!(confirm(&mut v), Visible);
    }

    #[test]
    fn an_exception_covers_one_share() {
        for second in [
            vec![unshare("s"), share("t")],
            vec![share("t")],
            // A share that restarts with the same ID is a new event.
            vec![unshare("s"), share("s")],
        ] {
            let mut v = Visibility::default();
            run(&mut v, [start("a"), share("s")]);
            assert_eq!(confirm(&mut v), Visible);
            assert_eq!(run(&mut v, second.clone()), HiddenForSharing, "{second:?}");
        }
    }

    #[test]
    fn ending_one_of_two_shares_reveals_nothing() {
        let mut v = Visibility::default();
        run(&mut v, [start("a"), share("s"), share("t")]);
        assert_eq!(confirm(&mut v), Visible);
        assert_eq!(run(&mut v, [unshare("t")]), HiddenForSharing);
        assert_eq!(run(&mut v, [unshare("t")]), HiddenForSharing);
        assert_eq!(run(&mut v, [unshare("s")]), Visible);
    }

    #[test]
    fn an_exception_covers_one_meeting() {
        let mut v = Visibility::default();
        run(&mut v, [start("a"), share("s")]);
        assert_eq!(confirm(&mut v), Visible);
        assert_eq!(run(&mut v, [switch("a", "b")]), HiddenForSharing);
        let back = run(&mut v, [switch("b", "a")]);
        assert_eq!(back, HiddenForSharing, "it never comes back");
        assert_eq!(confirm(&mut v), Visible);
        assert_eq!(run(&mut v, [end("a"), start("a")]), HiddenForSharing);
    }

    #[test]
    fn stale_confirmations_are_ignored() {
        for (between, expected) in [
            (vec![PanelEvent::Hide], HiddenByUser),
            (vec![share("t")], HiddenForSharing),
            (vec![unshare("s"), share("s")], HiddenForSharing),
            (vec![switch("a", "b")], HiddenForSharing),
            (vec![end("a"), start("a")], HiddenForSharing),
            (vec![end("a")], NoMeeting),
        ] {
            let mut v = Visibility::default();
            run(&mut v, [start("a"), share("s")]);
            let warning = v.apply(PanelEvent::Show).warning.unwrap();
            assert_eq!(run(&mut v, between.clone()), expected);
            let before = v.state();
            assert_eq!(before.warning, None, "{between:?} closes the warning");
            let after = v.apply(PanelEvent::ConfirmShow { warning });
            assert_eq!(after, before, "{between:?}");
        }
    }

    #[test]
    fn an_old_answer_does_not_answer_a_new_question() {
        let mut v = Visibility::default();
        run(&mut v, [start("a"), share("s")]);
        let old = v.apply(PanelEvent::Show).warning.unwrap();
        v.apply(PanelEvent::CancelShow { warning: old });
        let new = v.apply(PanelEvent::Show).warning.unwrap();
        assert_ne!(old, new);
        let state = v.apply(PanelEvent::ConfirmShow { warning: old });
        assert_eq!(state.presentation, HiddenForSharing);
        assert_eq!(state.warning, Some(new));
    }

    #[test]
    fn competing_starts_and_late_switches_change_nothing() {
        let mut v = Visibility::default();
        run(&mut v, [start("a"), PanelEvent::Hide]);
        let before = v.state();
        assert_eq!(v.apply(start("b")), before);
        assert_eq!(v.apply(switch("b", "c")), before);
        assert_eq!(run(&mut v, [end("a")]), NoMeeting);
    }
}
