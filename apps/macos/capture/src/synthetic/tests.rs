use std::sync::mpsc::Receiver;
use std::time::Instant;

use turnlilt_core::audio::{CaptureInput, Consumer, Gate, InputEvent};

use super::*;
use crate::input::tests::{WAIT, events, next};

fn start(script: Script) -> (Box<dyn CaptureInput>, Receiver<InputEvent>) {
    let (report, received) = events();
    let mut input = crate::synthetic(script, report);
    input.check();
    input.open();
    assert_eq!(next(&received), "Checked(Ok(Works))");
    (input, received)
}

fn opened(received: &Receiver<InputEvent>) -> (Consumer, Gate) {
    match received.recv_timeout(WAIT) {
        Ok(InputEvent::Opened { consumer, gate, .. }) => (consumer, gate),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_tone_arrives_whole_and_on_time() {
    let script = Script::default();
    let begun = clock::now();
    let (mut input, received) = start(script.clone());
    let (mut consumer, gate) = opened(&received);
    gate.open();
    let (mut samples, mut frames, mut first) = (Vec::new(), 0, None);
    while frames < 9_728 {
        let Some(batch) = consumer.read(&mut samples) else {
            assert!(clock::now() - begun < WAIT.as_nanos() as u64, "{frames}");
            thread::sleep(Duration::from_millis(5));
            continue;
        };
        assert_eq!(samples.len(), 512);
        assert_eq!(batch.gap, None);
        for (sample, frame) in samples.iter().zip(batch.offset..) {
            assert_eq!(*sample, script.sample(frame));
        }
        let (offset, time) = *first.get_or_insert((batch.offset, batch.host_time));
        let expected = script.time_of(batch.offset) - script.time_of(offset);
        let elapsed = batch.host_time - time;
        assert!(elapsed.abs_diff(expected) < 1_000, "{elapsed} {expected}");
        assert!((begun..clock::now()).contains(&batch.host_time));
        frames += samples.len() as u64;
    }
    input.close();
    assert_eq!(next(&received), "Closed(0)");
    let cutoff = gate.close();
    assert_eq!(cutoff.tail, None);
    while consumer.read(&mut samples).is_some() {
        frames += samples.len() as u64;
    }
    assert_eq!(consumer.finished(), Some(cutoff));
    assert_eq!(frames, cutoff.accepted);
}

#[test]
fn time_and_tone_stay_exact_in_a_recording_of_a_year() {
    let script = Script::default();
    let year = 365 * 86_400;
    let frame = year * u64::from(script.rate);
    assert_eq!(script.time_of(frame + 1), year * 1_000_000_000 + 20_833);
    assert_eq!(script.sample(frame), script.sample(0));
}

#[test]
fn zeros_are_recorded_like_any_other_sound() {
    let (_input, received) = start(Script {
        tone: None,
        ..Script::default()
    });
    let (mut consumer, gate) = opened(&received);
    gate.open();
    let longer_than_a_lost_device_may_be_quiet = Duration::from_millis(2_300);
    let event = received.recv_timeout(longer_than_a_lost_device_may_be_quiet);
    assert!(event.is_err());
    let mut samples = Vec::new();
    assert!(consumer.read(&mut samples).is_some());
    assert_eq!(samples, [0.0; 512]);
}

#[test]
fn refusals_come_from_the_check_or_the_open() {
    let (report, received) = events();
    let mut input = crate::synthetic(
        Script {
            check: Err(InputProblem::Denied),
            ..Script::default()
        },
        report,
    );
    input.check();
    input.open();
    input.close();
    assert_eq!(next(&received), "Checked(Err(Denied))");
    assert_eq!(next(&received), "NotOpened(Failed)");
    assert_eq!(next(&received), "Closed(0)");

    let (mut input, received) = start(Script {
        answer: Answer::Refuses(InputProblem::NotConnected),
        ..Script::default()
    });
    input.close();
    assert_eq!(next(&received), "NotOpened(NotConnected)");
    assert_eq!(next(&received), "Closed(0)");
}

#[test]
fn a_device_that_never_answers_stays_silent() {
    let (mut input, received) = start(Script {
        answer: Answer::Never,
        ..Script::default()
    });
    input.close();
    assert!(received.recv_timeout(Duration::from_millis(300)).is_err());
}

#[test]
fn a_close_during_a_slow_open_still_closes_the_device() {
    let begun = Instant::now();
    let (mut input, received) = start(Script {
        open_delay: Duration::from_secs(1),
        ..Script::default()
    });
    input.close();
    assert!(
        begun.elapsed() < Duration::from_millis(900),
        "calls return at once"
    );
    drop(opened(&received));
    assert!(begun.elapsed() >= Duration::from_secs(1));
    assert_eq!(next(&received), "Closed(0)");
}

#[test]
fn an_unplugged_device_keeps_what_it_delivered() {
    let (mut input, received) = start(Script {
        unplug_after: Some(24_064),
        ..Script::default()
    });
    let (mut consumer, gate) = opened(&received);
    gate.open();
    assert_eq!(next(&received), "Ended(DeviceGone)");
    let cutoff = gate.close();
    let (mut samples, mut end) = (Vec::new(), 0);
    while let Some(batch) = consumer.read(&mut samples) {
        end = batch.offset + 512;
    }
    assert_eq!(end, 24_064);
    assert_eq!(consumer.finished(), Some(cutoff));
    input.close();
    assert_eq!(next(&received), "Closed(0)");
}

#[test]
fn a_slow_close_keeps_capturing_but_nothing_after_the_cutoff_counts() {
    let (mut input, received) = start(Script {
        close_delay: Duration::from_millis(300),
        ..Script::default()
    });
    let (mut consumer, gate) = opened(&received);
    gate.open();
    thread::sleep(Duration::from_millis(100));
    let cutoff = gate.close();
    let stopped = clock::now();
    input.close();
    assert!(received.recv_timeout(Duration::from_millis(200)).is_err());
    assert_eq!(next(&received), "Closed(0)");
    let mut samples = Vec::new();
    while let Some(batch) = consumer.read(&mut samples) {
        assert!(batch.host_time < stopped);
    }
    assert_eq!(consumer.finished(), Some(cutoff));
}

#[test]
fn dropping_an_input_stops_its_device() {
    let (input, received) = start(Script::default());
    let (mut consumer, gate) = opened(&received);
    gate.open();
    drop(input);
    assert_eq!(next(&received), "Closed(0)");
    let mut samples = Vec::new();
    while consumer.read(&mut samples).is_some() {}
    thread::sleep(Duration::from_millis(50));
    assert_eq!(consumer.read(&mut samples), None);
}

#[test]
fn a_check_can_wait_for_the_user() {
    let (report, received) = events();
    let mut input = crate::synthetic(
        Script {
            check_delay: Duration::from_millis(2_500),
            ..Script::default()
        },
        report,
    );
    input.check();
    assert_eq!(next(&received), "NeedsAccess");
    assert_eq!(next(&received), "Checked(Ok(Works))");
}

#[test]
fn silence_is_reported_once_it_lasts_and_only_where_it_means_something() {
    let script = |reports_silence| Script {
        tone: None,
        reports_silence,
        ..Script::default()
    };
    let (_system, system) = start(script(true));
    let (_microphone, microphone) = start(script(false));
    assert_eq!(next(&system), "Opened(48000)");
    assert_eq!(next(&microphone), "Opened(48000)");
    let event = system.recv_timeout(WAIT);
    let Ok(InputEvent::Silent { since: Some(since) }) = event else {
        panic!("{event:?}");
    };
    assert!(clock::now() - since > 5_000_000_000);
    let said_again = system.recv_timeout(Duration::from_millis(500));
    assert!(said_again.is_err());
    assert!(microphone.try_recv().is_err());
}
