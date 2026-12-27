use std::sync::{Arc, Mutex};
use std::thread;

use turnlilt_core::audio::{CaptureInput, InputProblem};

use super::*;
use crate::input::Input;
use crate::input::tests::{WAIT, events, next};
use crate::synthetic::deliver;
use turnlilt_core::audio::InputEvent;

mod returns;

/// What the made-up Mac looks like, and every call that changed it.
struct Mac {
    version: (isize, isize),
    access: Access,
    grants: bool,
    default_input: Option<String>,
    connected: bool,
    alive: bool,
    format: Format,
    /// The rate that another app sets right before the listener works.
    rate_at_listen: Option<f64>,
    /// How long a start takes.
    start_time: Duration,
    /// The calls that fail, and how.
    fails: Vec<(&'static str, Refusal)>,
    calls: Vec<String>,
    /// The client data of the recording's callback and of the test's.
    client: usize,
    test_client: usize,
    output: Option<AudioObjectID>,
    /// Whether macOS lets the app hear the Mac.
    hears: bool,
    /// Whether the output and the test tap call back once they have started.
    output_runs: bool,
    tap_runs: bool,
    signal_client: usize,
    others_play: bool,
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
            rate_at_listen: None,
            start_time: Duration::ZERO,
            fails: Vec::new(),
            calls: Vec::new(),
            client: 0,
            test_client: 0,
            output: Some(OUTPUT),
            hears: true,
            output_runs: true,
            tap_runs: true,
            signal_client: 0,
            others_play: false,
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

    /// Calls the signal's callback once, if the output runs.
    fn run_output(&self) {
        let (client, runs) = {
            let mac = self.0.lock().unwrap();
            (mac.signal_client as *mut _, mac.output_runs)
        };
        if runs {
            crate::synthetic::play_once(client);
        }
    }

    /// Calls the test tap once, if it runs.
    fn run_tap(&self) {
        let (client, runs, hears) = {
            let mac = self.0.lock().unwrap();
            (mac.test_client as *mut _, mac.tap_runs, mac.hears)
        };
        if runs {
            let level = if hears { 1e-4 } else { 0.0 };
            deliver(client, &mut [level; 64], 0, clock::host_time());
        }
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
const OUTPUT: AudioObjectID = 50;
const TEST_AGGREGATE: AudioObjectID = 51;
const TEST_TAP: AudioObjectID = 52;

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
    fn default_output(&self) -> Option<AudioObjectID> {
        self.0.lock().unwrap().output
    }
    fn others_play(&self) -> bool {
        self.0.lock().unwrap().others_play
    }
    fn set_rate(&self, _: AudioObjectID, rate: f64) -> Result<(), Refusal> {
        self.call("set rate")?;
        self.set(|mac| mac.format.rate = rate);
        Ok(())
    }
    fn create_tap(&self, tapped: Tapped) -> Result<Tap, Refusal> {
        let (name, id, uid) = match tapped {
            Tapped::Others => ("create tap", TAP, "tap"),
            Tapped::Own => ("test: create tap", TEST_TAP, "test"),
        };
        self.call(name)?;
        let uid = uid.into();
        Ok(Tap { id, uid })
    }
    fn destroy_tap(&self, tap: AudioObjectID) -> Result<(), Refusal> {
        self.call(match tap {
            TAP => "destroy tap",
            TEST_TAP => "test: destroy tap",
            _ => panic!("{tap}"),
        })
    }
    fn create_aggregate(&self, tap: &str) -> Result<AudioObjectID, Refusal> {
        let (name, id) = match tap {
            "tap" => ("create aggregate", AGGREGATE),
            "test" => ("test: create aggregate", TEST_AGGREGATE),
            _ => panic!("{tap}"),
        };
        self.call(name).map(|()| id)
    }
    fn destroy_aggregate(&self, device: AudioObjectID) -> Result<(), Refusal> {
        self.call(match device {
            AGGREGATE => "destroy aggregate",
            TEST_AGGREGATE => "test: destroy aggregate",
            _ => panic!("{device}"),
        })
    }
    fn listen(&self, _: AudioObjectID, input: &Registration) -> Result<(), Refusal> {
        self.set(|mac| {
            mac.client = input.client() as usize;
            if let Some(rate) = mac.rate_at_listen.take() {
                mac.format.rate = rate;
            }
        });
        self.call("listen")
    }
    fn unlisten(&self, _: AudioObjectID, _: &Registration) {
        let _ = self.call("unlisten");
    }
    fn create_callback(
        &self,
        device: AudioObjectID,
        input: &Registration,
    ) -> Result<AudioDeviceIOProcID, Refusal> {
        if device == TEST_AGGREGATE {
            self.set(|mac| mac.test_client = input.client() as usize);
            return self.call("test: create callback").map(|()| None);
        }
        self.set(|mac| mac.client = input.client() as usize);
        self.call("create callback").map(|()| None)
    }
    fn create_signal(
        &self,
        _: AudioObjectID,
        input: &Registration,
    ) -> Result<AudioDeviceIOProcID, Refusal> {
        self.set(|mac| mac.signal_client = input.client() as usize);
        self.call("test: create signal").map(|()| None)
    }
    fn start(&self, device: AudioObjectID, _: AudioDeviceIOProcID) -> Result<(), Refusal> {
        match device {
            OUTPUT => {
                self.call("test: play")?;
                self.run_output();
                Ok(())
            }
            TEST_AGGREGATE => {
                self.call("test: start")?;
                self.run_tap();
                Ok(())
            }
            _ => {
                let time = self.0.lock().unwrap().start_time;
                thread::sleep(time);
                self.call("start")
            }
        }
    }
    fn stop(&self, device: AudioObjectID, _: AudioDeviceIOProcID) -> Result<(), Refusal> {
        self.call(match device {
            OUTPUT => "test: stop playing",
            TEST_AGGREGATE => "test: stop",
            _ => "stop",
        })
    }
    fn destroy_callback(
        &self,
        device: AudioObjectID,
        _: AudioDeviceIOProcID,
    ) -> Result<(), Refusal> {
        self.call(match device {
            OUTPUT => "test: destroy signal",
            TEST_AGGREGATE => "test: destroy callback",
            _ => "destroy callback",
        })
    }
}

/// The answer of a check that needs no user.
fn check(device: &mut Device<Fake>) -> Result<InputAccess, InputProblem> {
    (0..500)
        .find_map(|_| {
            let answer = device.check();
            if answer.is_none() {
                thread::sleep(Duration::from_millis(1));
            }
            answer
        })
        .expect("an answer")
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
    assert_eq!(check(&mut microphone), Ok(InputAccess::Works));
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
    assert_eq!(check(&mut system), Ok(InputAccess::Works));
    mac.take_calls();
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
        ((14, 2), Ok(InputAccess::Works)),
        ((15, 0), Ok(InputAccess::Works)),
        ((26, 1), Ok(InputAccess::Works)),
    ] {
        let mac = Fake::new();
        mac.set(|mac| mac.version = version);
        let mut system = device(&mac, Kind::SystemAudio);
        assert_eq!(check(&mut system), expected, "{version:?}");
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
    assert_eq!(check(&mut microphone), Err(InputProblem::NotConnected));
    assert_eq!(mac.take_calls(), [""; 0]);
    mac.set(|mac| mac.default_input = Some("mic-1".into()));
    assert_eq!(check(&mut microphone), Err(InputProblem::Denied));
    assert_eq!(mac.take_calls(), ["ask"]);
    mac.set(|mac| mac.access = Access::Denied);
    assert_eq!(check(&mut microphone), Err(InputProblem::Denied));
    assert_eq!(mac.take_calls(), [""; 0]);
    mac.set(|mac| {
        mac.access = Access::NotAsked;
        mac.grants = true;
    });
    assert_eq!(check(&mut microphone), Ok(InputAccess::Works));
}

#[test]
fn nothing_opens_without_a_check_or_after_permission_was_withdrawn() {
    let mac = Fake::new();
    let mut microphone = device(&mac, Kind::Microphone);
    assert_eq!(microphone.open().err(), Some(InputProblem::Failed));
    assert_eq!(check(&mut microphone), Ok(InputAccess::Works));
    mac.set(|mac| mac.access = Access::Denied);
    assert_eq!(microphone.open().err(), Some(InputProblem::Denied));
    assert_eq!(mac.take_calls(), [""; 0]);
}

#[test]
fn a_microphone_that_left_after_the_check_is_not_replaced() {
    let mac = Fake::new();
    let mut microphone = device(&mac, Kind::Microphone);
    assert_eq!(check(&mut microphone), Ok(InputAccess::Works));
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
        assert_eq!(check(&mut system), Ok(InputAccess::Works));
        mac.take_calls();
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
        assert_eq!(check(&mut system), Ok(InputAccess::Works));
        mac.take_calls();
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
    assert_eq!(next(&received), "Checked(Ok(Works))");
    assert!(received.recv_timeout(Duration::from_millis(400)).is_err());
    mac.set(|mac| mac.fails.clear());
    assert_eq!(next(&received), "NotOpened(Failed)");
}

/// The microphone may still be on, so nobody may say that it is closed.
#[test]
fn a_close_that_fails_is_not_reported_and_is_tried_again() {
    let mac = Fake::new();
    let mut microphone = device(&mac, Kind::Microphone);
    assert_eq!(check(&mut microphone), Ok(InputAccess::Works));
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
    assert_eq!(check(&mut microphone), Ok(InputAccess::Works));
    let _opened = microphone.open().unwrap();
    mac.set(|mac| mac.fails = vec![("destroy callback", Refusal::Gone)]);
    assert_eq!(close(&mut microphone), Some(0));
}

#[test]
fn loss_signals_count_once_they_are_confirmed() {
    use objc2_core_audio::*;
    let mac = Fake::new();
    let mut microphone = device(&mac, Kind::Microphone);
    assert_eq!(check(&mut microphone), Ok(InputAccess::Works));
    let _opened = microphone.open().unwrap();
    let now = clock::now();
    let mut lost = || microphone.lost(now);
    assert_eq!(lost(), None);

    mac.notify(kAudioDevicePropertyDeviceIsAlive);
    assert_eq!(lost(), None, "it is still alive");
    mac.set(|mac| mac.alive = false);
    mac.notify(kAudioDevicePropertyDeviceIsAlive);
    assert_eq!(lost(), Some(EndCause::DeviceGone));

    mac.notify(kAudioDevicePropertyNominalSampleRate);
    assert_eq!(lost(), None, "the rate is the same");
    mac.set(|mac| mac.format.rate = 44_100.0);
    mac.notify(kAudioDevicePropertyNominalSampleRate);
    assert_eq!(lost(), Some(EndCause::RateChanged));

    mac.notify(kAudioDevicePropertyIOStoppedAbnormally);
    assert_eq!(lost(), Some(EndCause::Stopped));
    mac.notify(kAudioHardwarePropertyServiceRestarted);
    assert_eq!(lost(), Some(EndCause::ServiceRestarted));

    mac.notify(kAudioDeviceProcessorOverload);
    mac.notify(kAudioDeviceProcessorOverload);
    assert_eq!(lost(), None, "an overload is only counted");
    assert_eq!(close(&mut microphone), Some(2));
}

#[test]
fn only_a_microphone_is_lost_without_callbacks_and_its_first_may_take_longer() {
    let mac = Fake::new();
    let (mut microphone, mut system) = (
        device(&mac, Kind::Microphone),
        device(&mac, Kind::SystemAudio),
    );
    assert_eq!(
        (check(&mut microphone), check(&mut system)),
        (Ok(InputAccess::Works), Ok(InputAccess::Works))
    );
    let _opened = (microphone.open().unwrap(), system.open().unwrap());
    let limit = 5 * SECOND;
    let last = |input: &Device<Fake>| input.parts.registration.as_ref().unwrap().last_callback();
    let opened = last(&microphone);
    assert_eq!(microphone.lost(opened + limit), None);
    let lost = Some(EndCause::NoCallbacks);
    assert_eq!(microphone.lost(opened + limit + 1), lost);
    assert_eq!(system.ended_at(opened + 10 * limit), None);

    // Zeros are silence, not a loss.
    let before = clock::now();
    let input = microphone.parts.registration.as_ref().unwrap();
    deliver(input.client(), &mut [0.0; 64], 0, clock::host_time());
    assert!(last(&microphone) >= before);
    assert_eq!(microphone.lost(before + 2 * SECOND), None);
    let last = last(&microphone);
    assert_eq!(microphone.lost(last + 2 * SECOND + 1), lost);
}

#[test]
fn the_worker_reports_a_loss_once_and_closes_late() {
    let mac = Fake::new();
    let (report, received) = events();
    let mut input = Input::start(device(&mac, Kind::Microphone), report);
    input.check();
    input.open();
    assert_eq!(next(&received), "Checked(Ok(Works))");
    // Holds the ring, like the runtime.
    let opened = received.recv_timeout(WAIT).unwrap();
    mac.set(|mac| mac.access = Access::Denied);
    assert!(next(&received).starts_with("Ended(AccessLost"));
    mac.notify(objc2_core_audio::kAudioDevicePropertyIOStoppedAbnormally);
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
    assert_eq!(next(&received), "Checked(Ok(Works))");
    let Ok(InputEvent::Opened { gate, .. }) = received.recv_timeout(WAIT) else {
        panic!("not opened");
    };
    gate.open();
    let client = mac.0.lock().unwrap().client as *mut _;
    let play = |frame| {
        deliver(client, &mut [0.5; 64], frame, clock::host_time());
    };
    play(1_000);
    mac.set(|mac| mac.access = Access::Denied);
    assert!(next(&received).starts_with("Ended(AccessLost"));
    play(1_064);
    assert_eq!(gate.close().accepted, 64);
}

#[test]
fn a_microphone_that_starts_slowly_is_not_lost() {
    let mac = Fake::new();
    mac.set(|mac| mac.start_time = Duration::from_millis(300));
    let mut microphone = device(&mac, Kind::Microphone);
    assert_eq!(check(&mut microphone), Ok(InputAccess::Works));
    let before = clock::now();
    let _opened = microphone.open().unwrap();
    // The five seconds begin after the start, not before it.
    let late = before + 5 * SECOND + SECOND / 5;
    assert_eq!(microphone.lost(late), None);
    let lost = Some(EndCause::NoCallbacks);
    assert_eq!(microphone.lost(clock::now() + 5 * SECOND), lost);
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
            fake.set(|mac| mac.access = Access::Denied);
        }
        InputEvent::Ended(_) => {
            let client = fake.0.lock().unwrap().client as *mut _;
            deliver(client, &mut [0.5; 64], 0, clock::host_time());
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
    assert_eq!(check(&mut microphone), Ok(InputAccess::Works));
    let _opened = microphone.open().unwrap();
    mac.notify(objc2_core_audio::kAudioDeviceProcessorOverload);
    let client = mac.0.lock().unwrap().client;
    crate::callback::during_callback(client, || assert_eq!(microphone.close(), None));

    crate::callback::reuse_slot(client);
    assert_eq!(close(&mut microphone), Some(1));
}

#[test]
fn a_look_plays_taps_and_opens_nothing() {
    let mac = Fake::new();
    let mut system = device(&mac, Kind::SystemAudio);
    assert_eq!(system.look(), Ok(InputAccess::Unknown));
    let mut microphone = device(&mac, Kind::Microphone);
    assert_eq!(microphone.look(), Ok(InputAccess::Works));
    assert_eq!(mac.take_calls(), [""; 0]);
    // It pins no device, so nothing can open after it.
    assert!(microphone.open().is_err() && system.open().is_err());

    mac.0.lock().unwrap().version = (14, 1);
    assert_eq!(system.look(), Err(InputProblem::Unsupported));
}

const TEST: [&str; 12] = [
    "test: create signal",
    "test: play",
    "test: create tap",
    "test: create aggregate",
    "test: create callback",
    "test: start",
    "test: stop",
    "test: destroy callback",
    "test: destroy aggregate",
    "test: destroy tap",
    "test: stop playing",
    "test: destroy signal",
];

const SECOND: u64 = 1_000_000_000;

#[test]
fn a_check_of_system_audio_hears_its_own_signal_and_leaves_nothing_behind() {
    let mac = Fake::new();
    let mut system = device(&mac, Kind::SystemAudio);
    assert_eq!(check(&mut system), Ok(InputAccess::Works));
    assert_eq!(mac.take_calls(), TEST);
}

/// Steps through a check at made-up times. A late callback of another test can delay a release for
/// longer than the steps take, so a step that only waits for one is repeated at the same time.
fn step(system: &mut Device<Fake>, now: u64) -> Option<InputAccess> {
    loop {
        let answer = system.check_system_audio(now);
        if answer.is_some() || system.test.as_ref().is_none_or(|test| !test.closing) {
            return answer.map(Result::unwrap);
        }
        thread::yield_now();
    }
}

fn steps(system: &mut Device<Fake>, from: u64, seconds: u64) -> Option<(u64, InputAccess)> {
    (0..seconds * 10).find_map(|tenths| {
        let answer = step(system, from + tenths * SECOND / 10)?;
        Some((tenths / 10, answer))
    })
}

/// The central promise: a tap that runs and delivers zeros never passes.
#[test]
fn zeros_never_pass_the_check_until_access_works() {
    let mac = Fake::new();
    mac.set(|mac| mac.hears = false);
    let mut system = device(&mac, Kind::SystemAudio);
    let start = clock::now();
    assert_eq!(steps(&mut system, start, 1), None);
    assert!(!system.needs_access());
    assert_eq!(steps(&mut system, start + SECOND, 119), None);
    assert!(system.needs_access());
    assert_eq!(system.open().err(), Some(InputProblem::Failed));
    let calls = mac.take_calls();
    let taps = count(&calls, "test: create tap");
    assert!((20..=24).contains(&taps), "every five seconds, not {taps}");
    assert_eq!(count(&calls, "create tap"), 0);

    // An output that no longer runs proves nothing against the zeros.
    let later = start + 120 * SECOND;
    mac.set(|mac| mac.output_runs = false);
    assert_eq!(steps(&mut system, later, 30), None);
    mac.set(|mac| mac.output = None);
    assert_eq!(steps(&mut system, later + 30 * SECOND, 30), None);

    // The user allows it. The next tap hears the signal.
    mac.set(|mac| {
        mac.hears = true;
        mac.output_runs = true;
        mac.output = Some(OUTPUT);
    });
    let answer = steps(&mut system, later + 60 * SECOND, 10);
    assert_eq!(answer.map(|(_, answer)| answer), Some(InputAccess::Works));

    // The old zeros say nothing about a later check.
    assert!(!system.needs_access());
    mac.set(|mac| (mac.output_runs, mac.hears) = (false, false));
    let answer = steps(&mut system, later + 70 * SECOND, 20);
    assert_eq!(answer, Some((5, InputAccess::Unknown)));
}

/// A slow wireless output, for example. Neither its zeros nor its missing callbacks mean anything.
#[test]
fn an_output_or_a_tap_that_does_not_run_yet_is_waited_for_and_never_means_no_access() {
    for hears in [true, false] {
        for output_runs in [true, false] {
            let mac = Fake::new();
            mac.set(|mac| {
                mac.hears = hears;
                mac.output_runs = output_runs;
                mac.tap_runs = !output_runs;
            });
            // A tap without the signal has only zeros.
            mac.set(|mac| mac.hears &= output_runs);
            let mut system = device(&mac, Kind::SystemAudio);
            let start = clock::now();
            let answer = steps(&mut system, start, 20);
            assert_eq!(answer, Some((5, InputAccess::Unknown)), "{output_runs}");
            assert!(!system.needs_access());
            assert_eq!(count(&mac.take_calls(), "test: create tap"), 1);
            assert!(system.open().is_ok());
            assert_eq!(close(&mut system), Some(0));
        }
    }
    // It runs after four seconds.
    let mac = Fake::new();
    mac.set(|mac| (mac.output_runs, mac.tap_runs) = (false, false));
    let mut system = device(&mac, Kind::SystemAudio);
    let start = clock::now();
    assert_eq!(steps(&mut system, start, 4), None);
    mac.set(|mac| (mac.output_runs, mac.tap_runs) = (true, true));
    mac.run_output();
    mac.run_tap();
    let answer = steps(&mut system, start + 4 * SECOND, 1);
    assert_eq!(answer, Some((0, InputAccess::Works)));
}

#[test]
fn a_test_that_cannot_run_lets_a_recording_start_and_is_undone() {
    let mac = Fake::new();
    mac.set(|mac| mac.output = None);
    let mut system = device(&mac, Kind::SystemAudio);
    assert_eq!(check(&mut system), Ok(InputAccess::Unknown));
    mac.set(|mac| mac.output = Some(OUTPUT));
    for (step, call) in TEST.into_iter().take(6).enumerate() {
        mac.set(|mac| mac.fails = vec![(call, Refusal::Other)]);
        mac.take_calls();
        let mut system = device(&mac, Kind::SystemAudio);
        assert_eq!(check(&mut system), Ok(InputAccess::Unknown), "{step}");
        let calls = mac.take_calls();
        let made = |call: &str| calls.iter().any(|made| made == call);
        assert_eq!(made("test: destroy signal"), step > 0, "{step}");
        assert_eq!(made("test: destroy tap"), step > 2, "{step}");
        assert_eq!(made("test: destroy aggregate"), step > 3, "{step}");
        assert_eq!(made("test: destroy callback"), step > 4, "{step}");
        assert!(system.open().is_ok(), "{step}");
        assert_eq!(close(&mut system), Some(0));
    }
}

#[test]
fn the_worker_asks_for_access_once_and_can_be_closed_meanwhile() {
    let mac = Fake::new();
    mac.set(|mac| mac.hears = false);
    let (report, received) = events();
    let mut input = Input::start(device(&mac, Kind::SystemAudio), report);
    input.check();
    input.open();
    assert_eq!(next(&received), "NeedsAccess");
    assert!(received.recv_timeout(Duration::from_millis(400)).is_err());
    input.close();
    assert_eq!(next(&received), "Closed(0)");
    let calls = mac.take_calls();
    assert_eq!(
        calls.last().map(String::as_str),
        Some("test: destroy signal")
    );
    assert!(!calls.iter().any(|call| call == "create tap"));
}

#[test]
fn an_open_during_the_check_waits_for_its_answer() {
    let mac = Fake::new();
    mac.set(|mac| mac.hears = false);
    let (report, received) = events();
    let mut input = Input::start(device(&mac, Kind::SystemAudio), report);
    input.check();
    input.open();
    assert_eq!(next(&received), "NeedsAccess");
    mac.set(|mac| mac.hears = true);
    assert_eq!(next(&received), "Checked(Ok(Works))");
    assert_eq!(next(&received), "Opened(48000)");
}

/// An open recording of system audio, with its ring.
fn recording(mac: &Fake) -> (Device<Fake>, Opened) {
    let mut system = device(mac, Kind::SystemAudio);
    assert_eq!(check(&mut system), Ok(InputAccess::Works));
    let opened = system.open().unwrap();
    opened.gate.open();
    mac.take_calls();
    (system, opened)
}

fn play(mac: &Fake, level: f32, frame: u64) {
    let client = mac.0.lock().unwrap().client as *mut _;
    deliver(client, &mut [level; 480], frame, clock::host_time());
}

/// Calls `ended_at` ten times per second, like the worker, and returns the first end.
fn wait(system: &mut Device<Fake>, from: u64, seconds: u64) -> Option<(u64, EndCause)> {
    (0..seconds * 10).find_map(|tenths| {
        let now = from + tenths * SECOND / 10;
        // A late callback of another test can delay a release.
        thread::sleep(Duration::from_micros(200));
        system
            .ended_at(now)
            .map(|cause| ((now - from) / SECOND, cause))
    })
}

/// Whatever the output does. A test during a recording could end a good one.
#[test]
fn a_silent_recording_goes_on_tests_nothing_and_says_since_when() {
    for output_runs in [true, false] {
        let mac = Fake::new();
        let (mut system, _opened) = recording(&mac);
        mac.set(|mac| {
            mac.hears = false;
            mac.output_runs = output_runs;
            mac.tap_runs = output_runs;
        });
        play(&mac, 0.5, 0);
        let heard = system.parts.registration.as_ref().unwrap().last_sound();
        play(&mac, 0.0, 480);
        assert_eq!(wait(&mut system, heard, 200), None);
        assert_eq!(mac.take_calls(), [""; 0]);
        assert_eq!(system.silent_since_at(heard + 5 * SECOND), None);
        let since = system.silent_since_at(heard + 5 * SECOND + 1);
        assert_eq!(since, Some(heard));
        play(&mac, 0.5, 960);
        assert_eq!(system.silent_since(), None);
    }
    // Not for a microphone, whose permission macOS tells.
    let mut microphone = device(&Fake::new(), Kind::Microphone);
    assert_eq!(check(&mut microphone), Ok(InputAccess::Works));
    let _opened = microphone.open().unwrap();
    assert_eq!(microphone.silent_since_at(u64::MAX), None);
}

#[test]
fn a_rebuilt_device_goes_on_in_the_same_recording_with_a_gap() {
    let mac = Fake::new();
    let (mut system, mut opened) = recording(&mac);
    play(&mac, 0.5, 9_600);
    play(&mac, 0.5, 10_080);
    let before = system.parts.registration.as_ref().unwrap().client();
    // The new output runs at another rate, and the new device counts from zero.
    mac.set(|mac| mac.format.rate = 44_100.0);
    mac.notify(objc2_core_audio::kAudioDevicePropertyNominalSampleRate);
    thread::sleep(Duration::from_millis(50));
    assert_eq!(system.ended(), None);
    let calls = mac.take_calls();
    let expected = [
        "stop",
        "destroy callback",
        "unlisten",
        "destroy aggregate",
        "destroy tap",
        "create tap",
        "create aggregate",
        "set rate",
        "listen",
        "create callback",
        "start",
    ];
    assert_eq!(calls, expected);
    // A late callback of the old device changes nothing.
    deliver(before, &mut [0.9; 480], 10_560, clock::host_time());
    play(&mac, 0.25, 0);
    play(&mac, 0.25, 480);

    let mut samples = Vec::new();
    let offsets: Vec<_> = std::iter::from_fn(|| {
        let batch = opened.consumer.read(&mut samples)?;
        assert!(samples.iter().all(|sample| *sample != 0.9));
        Some((batch.offset, batch.gap))
    })
    .collect();
    let [
        (9_600, None),
        (10_080, None),
        (first, Some(gap)),
        (second, None),
    ] = offsets[..]
    else {
        panic!("{offsets:?}");
    };
    assert_eq!((gap.start, gap.end, gap.dropped), (10_560, first, 0));
    // At least the 50 ms above, less the 10 ms that the last batch lasted.
    assert!(gap.end - gap.start >= 40 * 48, "{gap:?}");
    assert_eq!(second, first + 480);
}

#[test]
fn system_audio_ends_when_it_does_not_come_back_within_three_seconds() {
    for (step, refusal) in [
        ("destroy callback", Refusal::Other),
        ("create tap", Refusal::Other),
        ("start", Refusal::Gone),
    ] {
        let mac = Fake::new();
        let (mut system, _opened) = recording(&mac);
        mac.set(|mac| mac.fails = vec![(step, refusal)]);
        mac.notify(objc2_core_audio::kAudioDevicePropertyIOStoppedAbnormally);
        let end = wait(&mut system, clock::now(), 10);
        assert_eq!(end, Some((3, EndCause::Stopped)), "{step}");
        mac.set(|mac| mac.fails.clear());
        assert_eq!(close(&mut system), Some(0), "{step}");
    }
    // Back after two seconds.
    let mac = Fake::new();
    let (mut system, _opened) = recording(&mac);
    mac.set(|mac| mac.fails = vec![("create tap", Refusal::Other)]);
    mac.notify(objc2_core_audio::kAudioDevicePropertyIOStoppedAbnormally);
    let start = clock::now();
    assert_eq!(wait(&mut system, start, 2), None);
    mac.set(|mac| mac.fails.clear());
    assert_eq!(wait(&mut system, start + 2 * SECOND, 4), None);
    assert!(system.rebuilding.is_none());
}

fn count(calls: &[String], name: &str) -> usize {
    calls.iter().filter(|call| *call == name).count()
}

#[test]
fn a_tap_that_never_calls_back_while_an_app_plays_is_rebuilt_once_and_then_ends() {
    let mac = Fake::new();
    mac.set(|mac| mac.others_play = true);
    let (mut system, _opened) = recording(&mac);
    let start = clock::now();
    let (after, cause) = wait(&mut system, start, 20).expect("an end");
    assert_eq!(cause, EndCause::NoCallbacks);
    // Four seconds in reality. A rebuild notes the real time, which stands still here.
    assert!((3..=4).contains(&after), "{after}");
    assert_eq!(count(&mac.take_calls(), "create tap"), 1);

    // The same when the device before the rebuild did call back.
    let mac = Fake::new();
    mac.set(|mac| mac.others_play = true);
    let (mut system, _opened) = recording(&mac);
    play(&mac, 0.5, 0);
    let end = wait(&mut system, clock::now(), 20);
    assert_eq!(end.map(|(_, cause)| cause), Some(EndCause::NoCallbacks));
    assert_eq!(count(&mac.take_calls(), "create tap"), 1);

    // The same, but the rebuilt device works, and so does the next one.
    let mac = Fake::new();
    mac.set(|mac| mac.others_play = true);
    let (mut system, _opened) = recording(&mac);
    for round in 1..=3 {
        let last = system.parts.registration.as_ref().unwrap().last_callback();
        assert_eq!(wait(&mut system, last, 3), None, "{round}");
        assert_eq!(count(&mac.take_calls(), "create tap"), 1, "{round}");
        thread::sleep(Duration::from_millis(1));
        play(&mac, 0.5, 0);
    }
}

#[test]
fn a_tap_without_callbacks_goes_on_while_nothing_plays() {
    let mac = Fake::new();
    let (mut system, _opened) = recording(&mac);
    let start = clock::now();
    assert_eq!(wait(&mut system, start, 100), None);
    // A short sound is not enough to judge.
    mac.set(|mac| mac.others_play = true);
    assert_eq!(wait(&mut system, start + 100 * SECOND, 1), None);
    mac.set(|mac| mac.others_play = false);
    assert_eq!(wait(&mut system, start + 101 * SECOND, 5), None);
    assert_eq!(count(&mac.take_calls(), "create tap"), 0);
}

#[test]
fn a_microphone_whose_permission_is_withdrawn_ends_within_two_seconds() {
    let mac = Fake::new();
    let mut microphone = device(&mac, Kind::Microphone);
    assert_eq!(check(&mut microphone), Ok(InputAccess::Works));
    let _opened = microphone.open().unwrap();
    let opened = microphone.allowed;
    assert_eq!(microphone.ended_at(opened + SECOND + 1), None);
    mac.set(|mac| mac.access = Access::Denied);
    assert_eq!(microphone.ended_at(opened + 2 * SECOND), None);
    let since = opened + SECOND + 1;
    let lost = Some(EndCause::AccessLost { since });
    // The microphone goes on calling back, with zeros.
    play(&mac, 0.0, 0);
    assert_eq!(microphone.ended_at(since + SECOND + 1), lost);
}

#[test]
fn system_audio_whose_frames_restart_is_rebuilt() {
    let mac = Fake::new();
    let (mut system, mut opened) = recording(&mac);
    for frame in [9_600, 0, 480] {
        play(&mac, 0.5, frame);
    }
    // More than one step, because a late callback of another test can delay a rebuild.
    assert_eq!(wait(&mut system, clock::now(), 1), None);
    assert_eq!(count(&mac.take_calls(), "create tap"), 1);
    // The new device may start at any number.
    play(&mac, 0.5, 0);
    play(&mac, 0.5, 480);
    assert_eq!(system.ended(), None);
    assert_eq!(count(&mac.take_calls(), "create tap"), 0);
    let mut samples = Vec::new();
    let offsets: Vec<_> =
        std::iter::from_fn(|| Some(opened.consumer.read(&mut samples)?.offset)).collect();
    let [9_600, first, second] = offsets[..] else {
        panic!("{offsets:?}");
    };
    assert!(first >= 10_080);
    assert_eq!(second, first + 480);
}

#[test]
fn a_rebuild_waits_until_the_last_callback_has_returned() {
    let mac = Fake::new();
    let (mut system, _opened) = recording(&mac);
    let client = mac.0.lock().unwrap().client;
    crate::callback::during_callback(client, || {
        mac.notify(objc2_core_audio::kAudioDevicePropertyIOStoppedAbnormally);
        assert_eq!(system.ended(), None);
        assert_eq!(count(&mac.take_calls(), "create tap"), 0);
    });
    assert_eq!(wait(&mut system, clock::now(), 1), None);
    assert_eq!(count(&mac.take_calls(), "create tap"), 1);
}

#[test]
fn the_worker_reports_silence_its_end_and_a_loss_after_it() {
    let mac = Fake::new();
    let (report, received) = events();
    let mut input = Input::start(device(&mac, Kind::SystemAudio), report);
    input.check();
    input.open();
    assert_eq!(next(&received), "Checked(Ok(Works))");
    let opened = received.recv_timeout(WAIT);
    let Ok(InputEvent::Opened { gate, .. }) = opened else {
        panic!("{opened:?}");
    };
    gate.open();
    let event = received.recv_timeout(WAIT);
    assert!(
        matches!(event, Ok(InputEvent::Silent { since: Some(_) })),
        "{event:?}"
    );
    play(&mac, 0.5, 0);
    assert_eq!(next(&received), "Silent(None)");
    assert_eq!(gate.close().accepted, 480);
    mac.set(|mac| mac.fails = vec![("create tap", Refusal::Other)]);
    mac.notify(objc2_core_audio::kAudioDevicePropertyIOStoppedAbnormally);
    assert_eq!(next(&received), "Ended(Stopped)");
}
