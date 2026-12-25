//! The runtime around the coordinator, with a scripted capture host.
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tempfile::TempDir;
use turnlilt_core::session::{
    Blocker, Destination, Event, Generation, Inputs, MeetingSetup, OperationId, Phase, Problem,
    Source,
};
use turnlilt_core::{CaptureHost, Core, MeetingObserver, MeetingUpdate, Presentation};

const WAIT: Duration = Duration::from_secs(5);

/// Records each request. The test answers it.
struct Host(Mutex<Sender<OperationId>>);

impl CaptureHost for Host {
    fn check_inputs(&self, operation: OperationId, _: Generation, inputs: Inputs) {
        assert_eq!(inputs, Inputs::Both);
        self.0.lock().unwrap().send(operation).unwrap();
    }
    fn open_input(&self, _: OperationId, _: Generation, _: Source) {
        panic!("nothing may open before its setup is saved");
    }
    fn close_input(&self, _: OperationId, _: Generation, _: Source) {
        panic!("nothing was opened");
    }
    fn check_destination(&self, _: OperationId, _: Destination) {
        panic!("nothing records");
    }
}

/// `None` stands for "ready to quit".
struct Observer(Mutex<Sender<Option<MeetingUpdate>>>);

impl MeetingObserver for Observer {
    fn meeting_changed(&self, update: MeetingUpdate) {
        let _ = self.0.lock().unwrap().send(Some(update));
    }
    fn ready_to_quit(&self) {
        let _ = self.0.lock().unwrap().send(None);
    }
}

fn start() -> Event {
    Event::Start {
        setup: MeetingSetup {
            title: "Weekly Sync".into(),
            inputs: Inputs::Both,
        },
    }
}

fn problem(updates: &Receiver<Option<MeetingUpdate>>) -> Problem {
    loop {
        let update = updates.recv_timeout(WAIT).unwrap().unwrap();
        if let Some(problem) = update.meeting.problem {
            return problem;
        }
    }
}

#[test]
fn a_blocked_start_is_published_in_order_and_opens_nothing() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    let before = core.meeting();
    assert_eq!(core.meeting_event(start()), before, "no capture host yet");

    let (sender, checks) = mpsc::channel();
    assert!(core.attach_capture(Arc::new(Host(Mutex::new(sender.clone())))));
    assert!(!core.attach_capture(Arc::new(Host(Mutex::new(sender)))));
    let (sender, updates) = mpsc::channel();
    let _subscription = core.subscribe_meeting(Arc::new(Observer(Mutex::new(sender))));

    let preparing = core.meeting_event(start());
    assert_eq!(preparing.meeting.phase, Phase::Preparing);
    assert_eq!(updates.recv_timeout(WAIT).unwrap(), Some(preparing));
    let denied = Blocker::PermissionDenied {
        source: Source::Microphone,
    };
    let operation = checks.recv_timeout(WAIT).unwrap();
    let blocked = core.meeting_event(Event::InputsChecked {
        operation,
        result: Err(denied),
    });
    assert_eq!(blocked.meeting.phase, Phase::Idle);
    assert_eq!(blocked.panel.presentation, Presentation::NoMeeting);
    assert_eq!(problem(&updates), Problem::NotStarted { blocker: denied });

    core.meeting_event(start());
    core.meeting_event(Event::InputsChecked {
        operation: checks.recv_timeout(WAIT).unwrap(),
        result: Ok(()),
    });
    assert_eq!(
        problem(&updates),
        Problem::NotStarted {
            blocker: Blocker::SetupNotSaved
        }
    );
}

#[test]
fn quit_is_answered_once_and_ends_every_thread() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    let (sender, updates) = mpsc::channel();
    let _subscription = core.subscribe_meeting(Arc::new(Observer(Mutex::new(sender))));
    core.meeting_event(Event::Quit);
    core.meeting_event(Event::Quit);
    drop(core); // delivers what is queued and joins every thread
    assert_eq!(updates.iter().filter(Option::is_none).count(), 1);
}
