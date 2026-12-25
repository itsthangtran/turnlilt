use std::sync::{Arc, Mutex};
use std::thread;

use turnlilt_core::audio::{CaptureInput, InputProblem};

use super::*;
use crate::input::Input;
use crate::input::tests::{WAIT, events, next};
use crate::synthetic::deliver;
use turnlilt_core::audio::InputEvent;

/// What the made-up Mac looks like, and every call that changed it.
struct Mac {
    version: (isize, isize),
    access: Access,
    grants: bool,
    default_input: Option<String>,
    connected: bool,
    alive: bool,
    format: Format,
    /// How long a start takes.
    start_time: Duration,
    /// The calls that fail, and how.
    fails: Vec<(&'static str, Refusal)>,
    calls: Vec<String>,
    /// The client data of the running callback.
    client: usize,
}

#[derive(Clone)]
struct Fake(Arc<Mutex<Mac>>);

impl Fake {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(Mac {
            version: (14, 2),
            access: Access::Allowed,
            grants: false,
            default_input: Some("mic-1".into()),
            connected: true,
            alive: true,
            format: Format {
                rate: 48_000.0,
                is_float: true,
            },
            start_time: Duration::ZERO,
            fails: Vec::new(),
            calls: Vec::new(),
            client: 0,
        })))
    }

    fn set(&self, change: impl FnOnce(&mut Mac)) {
        change(&mut self.0.lock().unwrap());
    }

    fn call(&self, name: &'static str) -> Result<(), Refusal> {
        let mut mac = self.0.lock().unwrap();
        mac.calls.push(name.into());
        match mac.fails.iter().find(|(fails, _)| *fails == name) {
            Some((_, refusal)) => Err(*refusal),
            None => Ok(()),
        }
    }

    fn take_calls(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().unwrap().calls)
    }

    /// Calls the listener as Core Audio would.
    fn notify(&self, selector: u32) {
        let mut address = objc2_core_audio::AudioObjectPropertyAddress {
            mSelector: selector,
            mScope: 0,
            mElement: 0,
        };
        let client = self.0.lock().unwrap().client;
        // SAFETY: one address, valid for the call.
        unsafe {
            crate::callback::property_changed(
                DEVICE,
                1,
                std::ptr::NonNull::from(&mut address),
                client as *mut _,
            )
        };
    }
}

const DEVICE: AudioObjectID = 40;
const AGGREGATE: AudioObjectID = 41;
const TAP: AudioObjectID = 42;

impl Hal for Fake {
    fn version(&self) -> (isize, isize) {
        self.0.lock().unwrap().version
    }
    fn microphone_access(&self) -> Access {
        self.0.lock().unwrap().access
    }
    fn ask_for_microphone(&self) -> bool {
        let _ = self.call("ask");
        self.0.lock().unwrap().grants
    }
    fn default_input(&self) -> Option<String> {
        self.0.lock().unwrap().default_input.clone()
    }
    fn device(&self, uid: &str) -> Option<AudioObjectID> {
        let _ = self.call("find");
        assert_eq!(uid, "mic-1", "the device of the check, not a later default");
        self.0.lock().unwrap().connected.then_some(DEVICE)
    }
    fn is_alive(&self, _: AudioObjectID) -> bool {
        self.0.lock().unwrap().alive
    }
    fn format(&self, _: AudioObjectID) -> Result<Format, Refusal> {
        Ok(self.0.lock().unwrap().format)
    }
    fn create_tap(&self) -> Result<Tap, Refusal> {
        self.call("create tap")?;
        Ok(Tap {
            id: TAP,
            uid: "tap".into(),
        })
    }
    fn destroy_tap(&self, tap: AudioObjectID) -> Result<(), Refusal> {
        assert_eq!(tap, TAP);
        self.call("destroy tap")
    }
    fn create_aggregate(&self, tap: &str) -> Result<AudioObjectID, Refusal> {
        assert_eq!(tap, "tap");
        self.call("create aggregate")?;
        Ok(AGGREGATE)
    }
    fn destroy_aggregate(&self, device: AudioObjectID) -> Result<(), Refusal> {
        assert_eq!(device, AGGREGATE);
        self.call("destroy aggregate")
    }
    fn listen(&self, _: AudioObjectID, input: &Registration) -> Result<(), Refusal> {
        self.set(|mac| mac.client = input.client() as usize);
        self.call("listen")
    }
    fn unlisten(&self, _: AudioObjectID, _: &Registration) {
        let _ = self.call("unlisten");
    }
    fn create_callback(
        &self,
        _: AudioObjectID,
        _: &Registration,
    ) -> Result<AudioDeviceIOProcID, Refusal> {
        self.call("create callback").map(|()| None)
    }
    fn start(&self, _: AudioObjectID, _: AudioDeviceIOProcID) -> Result<(), Refusal> {
        let time = self.0.lock().unwrap().start_time;
        thread::sleep(time);
        self.call("start")
    }
    fn stop(&self, _: AudioObjectID, _: AudioDeviceIOProcID) -> Result<(), Refusal> {
        self.call("stop")
    }
    fn destroy_callback(&self, _: AudioObjectID, _: AudioDeviceIOProcID) -> Result<(), Refusal> {
        self.call("destroy callback")
    }
}

fn device(mac: &Fake, kind: Kind) -> Device<Fake> {
    Device::new(mac.clone(), kind)
}

const MICROPHONE_CLOSE: [&str; 3] = ["stop", "destroy callback", "unlisten"];

/// A late callback of another test in the same slot can delay the end, so this tries again.
fn close(device: &mut Device<Fake>) -> Option<u32> {
    (0..500).find_map(|_| {
        let closed = device.close();
        if closed.is_none() {
            thread::sleep(Duration::from_millis(10));
        }
        closed
    })
}

#[test]
fn a_microphone_opens_and_closes_in_order() {
    let mac = Fake::new();
    let mut microphone = device(&mac, Kind::Microphone);
    assert_eq!(microphone.check(), Ok(()));
    assert_eq!(mac.take_calls(), [""; 0], "a check opens nothing");
    assert_eq!(microphone.open().map(|opened| opened.rate), Ok(48_000));
    assert_eq!(
        mac.take_calls(),
        ["find", "listen", "create callback", "start"]
    );
    assert_eq!(close(&mut microphone), Some(0));
    assert_eq!(mac.take_calls(), MICROPHONE_CLOSE);
}

#[test]
fn system_audio_opens_a_tap_and_removes_it_last() {
    let mac = Fake::new();
    let mut system = device(&mac, Kind::SystemAudio);
    assert_eq!(system.check(), Ok(()));
    assert!(system.open().is_ok());
    let opened = [
        "create tap",
        "create aggregate",
        "listen",
        "create callback",
        "start",
    ];
    assert_eq!(mac.take_calls(), opened);
    assert_eq!(close(&mut system), Some(0));
    let closed = [
        "stop",
        "destroy callback",
        "unlisten",
        "destroy aggregate",
        "destroy tap",
    ];
    assert_eq!(mac.take_calls(), closed);
}

#[test]
fn system_audio_needs_macos_14_2() {
    for (version, expected) in [
        ((14, 0), Err(InputProblem::Unsupported)),
        ((14, 1), Err(InputProblem::Unsupported)),
        ((14, 2), Ok(())),
        ((15, 0), Ok(())),
        ((26, 1), Ok(())),
    ] {
        let mac = Fake::new();
        mac.set(|mac| mac.version = version);
        let mut system = device(&mac, Kind::SystemAudio);
        assert_eq!(system.check(), expected, "{version:?}");
        assert_eq!(system.open().is_ok(), expected.is_ok(), "{version:?}");
        assert_eq!(
            mac.take_calls().is_empty(),
            expected.is_err(),
            "{version:?}"
        );
        assert_eq!(close(&mut system), Some(0));
    }
}

#[test]
fn the_user_is_asked_once_and_only_about_a_connected_microphone() {
    let mac = Fake::new();
    mac.set(|mac| {
        mac.access = Access::NotAsked;
        mac.default_input = None;
    });
    let mut microphone = device(&mac, Kind::Microphone);
    assert_eq!(microphone.check(), Err(InputProblem::NotConnected));
    assert_eq!(mac.take_calls(), [""; 0]);
    mac.set(|mac| mac.default_input = Some("mic-1".into()));
    assert_eq!(microphone.check(), Err(InputProblem::Denied));
    assert_eq!(mac.take_calls(), ["ask"]);
    mac.set(|mac| mac.access = Access::Denied);
    assert_eq!(microphone.check(), Err(InputProblem::Denied));
    assert_eq!(mac.take_calls(), [""; 0]);
    mac.set(|mac| {
        mac.access = Access::NotAsked;
        mac.grants = true;
    });
    assert_eq!(microphone.check(), Ok(()));
}

#[test]
fn nothing_opens_without_a_check_or_after_permission_was_withdrawn() {
    let mac = Fake::new();
    let mut microphone = device(&mac, Kind::Microphone);
    assert_eq!(microphone.open().err(), Some(InputProblem::Failed));
    assert_eq!(microphone.check(), Ok(()));
    mac.set(|mac| mac.access = Access::Denied);
    assert_eq!(microphone.open().err(), Some(InputProblem::Denied));
    assert_eq!(mac.take_calls(), [""; 0]);
}

#[test]
fn a_microphone_that_left_after_the_check_is_not_replaced() {
    let mac = Fake::new();
    let mut microphone = device(&mac, Kind::Microphone);
    assert_eq!(microphone.check(), Ok(()));
    mac.set(|mac| {
        mac.connected = false;
        mac.default_input = Some("mic-2".into());
    });
    assert_eq!(microphone.open().err(), Some(InputProblem::NotConnected));
}

#[test]
fn formats_that_the_core_cannot_take_are_refused_and_leave_nothing_open() {
    for (rate, is_float) in [
        (48_000.0, false),
        (44_100.5, true),
        (4_000.0, true),
        (384_000.0, true),
    ] {
        let mac = Fake::new();
        mac.set(|mac| mac.format = Format { rate, is_float });
        let mut system = device(&mac, Kind::SystemAudio);
        assert_eq!(system.check(), Ok(()));
        assert_eq!(system.open().err(), Some(InputProblem::Unsupported));
        let calls = mac.take_calls();
        assert_eq!(calls[2..], ["destroy aggregate", "destroy tap"], "{rate}");
    }
}

/// Every step of opening that can fail, and what must be undone.
#[test]
fn a_failed_open_undoes_every_earlier_step() {
    let undo = [
        "stop",
        "destroy callback",
        "unlisten",
        "destroy aggregate",
        "destroy tap",
    ];
    for (step, from) in [
        ("create tap", 5),
        ("create aggregate", 4),
        ("listen", 2),
        ("create callback", 2),
        ("start", 0),
    ] {
        let mac = Fake::new();
        mac.set(|mac| mac.fails = vec![(step, Refusal::Other)]);
        let mut system = device(&mac, Kind::SystemAudio);
        assert_eq!(system.check(), Ok(()));
        assert_eq!(system.open().err(), Some(InputProblem::Failed), "{step}");
        let calls = mac.take_calls();
        let failed = calls.iter().position(|call| call == step).unwrap();
        assert_eq!(calls[failed + 1..], undo[from..], "{step}");
    }
}

/// "It did not open" would mean that the microphone is off.
#[test]
fn a_failed_open_answers_only_once_everything_is_released() {
    let mac = Fake::new();
    mac.set(|mac| {
        mac.fails = vec![
            ("start", Refusal::Other),
            ("destroy callback", Refusal::Other),
        ];
    });
    let (report, received) = events();
    let mut input = Input::start(device(&mac, Kind::Microphone), report);
    input.check();
    input.open();
    assert_eq!(next(&received), "Checked(Ok(()))");
    assert!(received.recv_timeout(Duration::from_millis(400)).is_err());
    mac.set(|mac| mac.fails.clear());
    assert_eq!(next(&received), "NotOpened(Failed)");
}

/// The microphone may still be on, so nobody may say that it is closed.
#[test]
fn a_close_that_fails_is_not_reported_and_is_tried_again() {
    let mac = Fake::new();
    let mut microphone = device(&mac, Kind::Microphone);
    assert_eq!(microphone.check(), Ok(()));
    let opened = microphone.open().unwrap();
    mac.set(|mac| mac.fails = vec![("destroy callback", Refusal::Other)]);
    assert_eq!(microphone.close(), None);
    assert_eq!(microphone.close(), None);
    drop(opened);
    mac.set(|mac| mac.fails.clear());
    mac.take_calls();
    assert_eq!(close(&mut microphone), Some(0));
    assert_eq!(mac.take_calls(), MICROPHONE_CLOSE);
}

#[test]
fn a_device_that_is_gone_counts_as_closed() {
    let mac = Fake::new();
    let mut microphone = device(&mac, Kind::Microphone);
    assert_eq!(microphone.check(), Ok(()));
    let _opened = microphone.open().unwrap();
    mac.set(|mac| mac.fails = vec![("destroy callback", Refusal::Gone)]);
    assert_eq!(close(&mut microphone), Some(0));
}

#[test]
fn loss_signals_end_an_input_once_they_are_confirmed() {
    use objc2_core_audio::*;
    let mac = Fake::new();
    let mut system = device(&mac, Kind::SystemAudio);
    assert_eq!(system.check(), Ok(()));
    let _opened = system.open().unwrap();
    assert_eq!(system.ended(), None);

    mac.notify(kAudioDevicePropertyDeviceIsAlive);
    assert_eq!(system.ended(), None, "it is still alive");
    mac.set(|mac| mac.alive = false);
    mac.notify(kAudioDevicePropertyDeviceIsAlive);
    assert_eq!(system.ended(), Some(EndCause::DeviceGone));

    mac.notify(kAudioDevicePropertyNominalSampleRate);
    assert_eq!(system.ended(), None, "the rate is the same");
    mac.set(|mac| mac.format.rate = 44_100.0);
    mac.notify(kAudioDevicePropertyNominalSampleRate);
    assert_eq!(system.ended(), Some(EndCause::RateChanged));

    mac.notify(kAudioDevicePropertyIOStoppedAbnormally);
    assert_eq!(system.ended(), Some(EndCause::Stopped));
    mac.notify(kAudioHardwarePropertyServiceRestarted);
    assert_eq!(system.ended(), Some(EndCause::ServiceRestarted));

    mac.notify(kAudioDeviceProcessorOverload);
    mac.notify(kAudioDeviceProcessorOverload);
    assert_eq!(system.ended(), None, "an overload is only counted");
    assert_eq!(close(&mut system), Some(2));
}

#[test]
fn only_a_microphone_is_lost_after_two_seconds_without_a_callback() {
    let mac = Fake::new();
    let (mut microphone, mut system) = (
        device(&mac, Kind::Microphone),
        device(&mac, Kind::SystemAudio),
    );
    assert_eq!((microphone.check(), system.check()), (Ok(()), Ok(())));
    let _opened = (microphone.open().unwrap(), system.open().unwrap());
    let limit = CALLBACK_LIMIT.as_nanos() as u64;
    let last = |input: &Device<Fake>| input.parts.registration.as_ref().unwrap().last_callback();
    let opened = last(&microphone);
    assert_eq!(microphone.ended_at(opened + limit), None);
    let lost = Some(EndCause::NoCallbacks);
    assert_eq!(microphone.ended_at(opened + limit + 1), lost);
    assert_eq!(system.ended_at(opened + 10 * limit), None);

    // Zeros are silence, not a loss.
    let before = clock::now();
    let input = microphone.parts.registration.as_ref().unwrap();
    deliver(input, &mut [0.0; 64], 0, clock::host_time());
    assert!(last(&microphone) >= before);
    assert_eq!(microphone.ended_at(before + limit), None);
}

#[test]
fn the_worker_reports_a_loss_once_and_closes_late() {
    let mac = Fake::new();
    let (report, received) = events();
    let mut input = Input::start(device(&mac, Kind::Microphone), report);
    input.check();
    input.open();
    assert_eq!(next(&received), "Checked(Ok(()))");
    // Holds the ring, like the runtime.
    let opened = received.recv_timeout(WAIT).unwrap();
    mac.set(|mac| mac.alive = false);
    mac.notify(objc2_core_audio::kAudioDevicePropertyDeviceIsAlive);
    assert_eq!(next(&received), "Ended(DeviceGone)");
    mac.notify(objc2_core_audio::kAudioDevicePropertyDeviceIsAlive);
    mac.set(|mac| mac.fails = vec![("destroy callback", Refusal::Other)]);
    input.close();
    assert!(received.recv_timeout(Duration::from_millis(400)).is_err());
    mac.set(|mac| mac.fails.clear());
    assert_eq!(next(&received), "Closed(0)");
    drop(opened);
}

#[test]
fn no_frame_counts_after_the_end_of_an_input() {
    let mac = Fake::new();
    let (report, received) = events();
    let mut input = Input::start(device(&mac, Kind::Microphone), report);
    input.check();
    input.open();
    assert_eq!(next(&received), "Checked(Ok(()))");
    let Ok(InputEvent::Opened { gate, .. }) = received.recv_timeout(WAIT) else {
        panic!("not opened");
    };
    gate.open();
    let client = mac.0.lock().unwrap().client as *mut std::ffi::c_void;
    let play = |frame| {
        crate::synthetic::deliver_to(client, &mut [0.5; 64], frame, clock::host_time());
    };
    play(1_000);
    // The device counts from zero again.
    play(0);
    play(64);
    assert_eq!(next(&received), "Ended(FramesRestarted)");
    play(1_064);
    assert_eq!(gate.close().accepted, 64);
}

#[test]
fn a_microphone_that_starts_slowly_is_not_lost() {
    let mac = Fake::new();
    mac.set(|mac| mac.start_time = Duration::from_millis(2_300));
    let (report, received) = events();
    let mut input = Input::start(device(&mac, Kind::Microphone), report);
    input.check();
    input.open();
    assert_eq!(next(&received), "Checked(Ok(()))");
    let Ok(InputEvent::Opened { gate, .. }) = received.recv_timeout(WAIT) else {
        panic!("not opened");
    };
    gate.open();
    thread::sleep(Duration::from_millis(50));
    let client = mac.0.lock().unwrap().client as *mut std::ffi::c_void;
    crate::synthetic::deliver_to(client, &mut [0.5; 64], 0, clock::host_time());
    let event = received.recv_timeout(Duration::from_millis(300));
    assert!(event.is_err(), "{event:?}");
    assert_eq!(gate.close().accepted, 64);
}

/// Whoever hears of the end may close the gate at once, so no frame may count between the two.
#[test]
fn the_gate_is_closed_before_the_end_is_reported() {
    let mac = Fake::new();
    let (sender, received) = std::sync::mpsc::channel();
    let fake = mac.clone();
    let mut opened = None;
    let report = Box::new(move |event| match event {
        InputEvent::Opened { gate, consumer, .. } => {
            gate.open();
            opened = Some((gate, consumer));
            fake.notify(objc2_core_audio::kAudioDevicePropertyIOStoppedAbnormally);
        }
        InputEvent::Ended(_) => {
            let client = fake.0.lock().unwrap().client as *mut std::ffi::c_void;
            crate::synthetic::deliver_to(client, &mut [0.5; 64], 0, clock::host_time());
            let accepted = opened.as_ref().map(|(gate, _)| gate.close().accepted);
            sender.send(accepted).unwrap();
        }
        _ => {}
    });
    let mut input = Input::start(device(&mac, Kind::Microphone), report);
    input.check();
    input.open();
    assert_eq!(received.recv_timeout(WAIT), Ok(Some(0)));
}

#[test]
fn a_close_that_has_to_wait_keeps_the_count_of_overloads() {
    let mac = Fake::new();
    let mut microphone = device(&mac, Kind::Microphone);
    assert_eq!(microphone.check(), Ok(()));
    let _opened = microphone.open().unwrap();
    mac.notify(objc2_core_audio::kAudioDeviceProcessorOverload);
    let client = mac.0.lock().unwrap().client;
    crate::callback::during_callback(client, || assert_eq!(microphone.close(), None));

    // Other inputs open until one has the slot.
    let mut others = Vec::new();
    while !others
        .iter()
        .any(|other: &Registration| crate::callback::share_a_slot(other.client() as usize, client))
    {
        let (producer, _consumer, _gate) = audio_port(48_000).unwrap();
        others.push(Registration::new(producer).expect("a free slot"));
    }
    assert_eq!(close(&mut microphone), Some(1));
}
