//! A microphone that is lost and comes back in the same recording.

use std::f64::consts::TAU;

use objc2_core_audio::{
    kAudioDeviceProcessorOverload, kAudioDevicePropertyDeviceIsAlive,
    kAudioDevicePropertyIOStoppedAbnormally, kAudioDevicePropertyNominalSampleRate,
};

use super::*;
use crate::callback::during_callback;

const STOPPED: u32 = kAudioDevicePropertyIOStoppedAbnormally;
const RATE_CHANGED: u32 = kAudioDevicePropertyNominalSampleRate;
const ALIVE: u32 = kAudioDevicePropertyDeviceIsAlive;

/// An open recording of a microphone, with its ring.
fn recording(mac: &Fake) -> (Device<Fake>, Opened) {
    let mut microphone = device(mac, Kind::Microphone);
    assert_eq!(check(&mut microphone), Ok(InputAccess::Works));
    let opened = microphone.open().unwrap();
    opened.gate.open();
    mac.take_calls();
    (microphone, opened)
}

fn last_batch(microphone: &Device<Fake>) -> u64 {
    let input = microphone.parts.registration.as_ref().unwrap();
    input.last_callback()
}

/// One tick at a made-up time. That time stands still while a late callback of another test is in the
/// same slot. Otherwise the worker would lose as many ticks as fit into the real time of the callback.
fn tick(microphone: &mut Device<Fake>, now: u64) -> Option<EndCause> {
    let limit = std::time::Instant::now() + WAIT;
    let next = |microphone: &Device<Fake>| microphone.returning.as_ref().map(|lost| lost.next);
    // Only a late callback moves the next attempt by this much.
    let refused = Some(now + RETRY.as_nanos() as u64);
    loop {
        let before = next(microphone);
        let end = microphone.ended_at(now);
        if before == refused || next(microphone) != refused {
            return end;
        }
        if let Some(lost) = &mut microphone.returning {
            lost.next = now;
        }
        assert!(std::time::Instant::now() < limit, "a callback never left");
        thread::yield_now();
    }
}

/// Ticks until the microphone is open again, but not for longer than this.
fn reopened(microphone: &mut Device<Fake>, from: u64, seconds: u64) -> bool {
    (0..seconds * 10).any(|tenths| {
        assert_eq!(tick(microphone, from + tenths * SECOND / 10), None);
        microphone
            .returning
            .as_ref()
            .is_some_and(|lost| lost.is_open)
    })
}

/// A tone from a device, as batches of 10 ms with their true times.
struct Tone {
    rate: u32,
    frame: u64,
    host_time: u64,
}

impl Tone {
    const HERTZ: f64 = 1_000.0;

    /// The tone depends only on the time, so a wrong rate or place is heard.
    fn play(&mut self, mac: &Fake, batches: u32) {
        let client = mac.0.lock().unwrap().client as *mut _;
        for _ in 0..batches {
            let count = u64::from(self.rate / 100);
            let at = |i: u64| self.host_time as f64 / 1e9 + i as f64 / f64::from(self.rate);
            let mut samples: Vec<_> = (0..count)
                .map(|i| (TAU * Self::HERTZ * (at(i) % 1.0)).sin() as f32)
                .collect();
            let time = clock::host_time_at(self.host_time);
            deliver(client, &mut samples, self.frame, time);
            self.frame += count;
            self.host_time += SECOND / 100;
        }
    }
}

type Heard = Vec<(turnlilt_core::audio::Batch, Vec<f32>)>;

fn hear(opened: &mut Opened) -> Heard {
    let mut samples = Vec::new();
    std::iter::from_fn(|| {
        let batch = opened.consumer.read(&mut samples)?;
        Some((batch, samples.clone()))
    })
    .collect()
}

#[test]
fn every_loss_of_a_microphone_is_told_and_the_same_device_goes_on() {
    type Change = fn(&mut Mac);
    let cases: [(EndCause, Option<u32>, Change, Change); 4] = [
        (
            EndCause::RateChanged,
            Some(RATE_CHANGED),
            |mac| mac.format.rate = 24_000.0,
            |_| {},
        ),
        (EndCause::Stopped, Some(STOPPED), |_| {}, |_| {}),
        (EndCause::NoCallbacks, None, |_| {}, |_| {}),
        (
            EndCause::DeviceGone,
            Some(ALIVE),
            |mac| (mac.alive, mac.connected) = (false, false),
            |mac| (mac.alive, mac.connected) = (true, true),
        ),
    ];
    for (cause, selector, breaks, returns) in cases {
        let mac = Fake::new();
        let (mut microphone, mut opened) = recording(&mac);
        play(&mac, 0.5, 9_600);
        assert_eq!((microphone.ended(), microphone.away()), (None, None));
        mac.set(breaks);
        if let Some(selector) = selector {
            mac.notify(selector);
        }
        let lost = last_batch(&microphone) + 2 * SECOND + 1;
        // Told before the attempt, because that can block.
        assert_eq!(microphone.ended_at(lost), None);
        assert_eq!(microphone.away(), Some(cause));
        assert_eq!(count(&mac.take_calls(), "start"), 0, "{cause:?}");
        if cause == EndCause::DeviceGone {
            assert!(!reopened(&mut microphone, lost, 100));
            assert_eq!(count(&mac.take_calls(), "start"), 0);
        }
        // Longer than the last batch, so that something is missing.
        thread::sleep(Duration::from_millis(20));
        mac.set(returns);
        assert!(
            reopened(&mut microphone, lost + 100 * SECOND, 2),
            "{cause:?}"
        );
        assert_eq!(microphone.away(), Some(cause), "it has not delivered yet");
        play(&mac, 0.25, 0);
        assert_eq!(microphone.ended(), None);
        assert_eq!(microphone.away(), None, "{cause:?}");
        play(&mac, 0.25, 480);
        assert_eq!(microphone.ended(), None);

        let calls = mac.take_calls();
        for never in ["ask", "set rate"] {
            assert_eq!(count(&calls, never), 0, "{cause:?}: {never}");
        }
        assert_eq!(count(&calls, "start"), 1, "{cause:?}");
        let heard = hear(&mut opened);
        let gaps = heard.iter().filter(|(batch, _)| batch.gap.is_some());
        assert_eq!(gaps.count(), 1, "{cause:?}");
        assert_eq!(heard[0].0.offset, 9_600);
        assert_eq!(close(&mut microphone), Some(0), "{cause:?}");
    }
}

/// A headset that changes its rate when a call begins and when it ends, and once in between.
#[test]
fn a_new_rate_keeps_the_clock_the_pitch_and_the_rate_of_the_recording() {
    let mac = Fake::new();
    let (mut microphone, mut opened) = recording(&mac);
    let start = clock::now();
    let mut tone = Tone {
        rate: 48_000,
        frame: 5_000,
        host_time: start,
    };
    tone.play(&mac, 100);
    let mut pauses = Vec::new();
    for rate in [24_000, 16_000, 16_000, 44_100, 48_000] {
        mac.set(|mac| mac.format.rate = f64::from(rate));
        mac.notify(if rate == tone.rate {
            STOPPED
        } else {
            RATE_CHANGED
        });
        assert!(reopened(&mut microphone, clock::now(), 60), "{rate}");
        pauses.push(tone.host_time);
        tone = Tone {
            rate,
            frame: 7,
            host_time: tone.host_time + SECOND / 2,
        };
        for _ in 0..100 {
            tone.play(&mac, 1);
            microphone.ended();
        }
        assert_eq!(microphone.away(), None);
    }

    let heard = hear(&mut opened);
    let mut end = 5_000;
    let mut found = Vec::new();
    for (batch, samples) in &heard {
        // The recording's frames follow the clock: 48 in each millisecond, also across the gaps.
        let since = batch.host_time.abs_diff(start) as f64 / 1e9;
        let expected = 5_000.0 + since * 48_000.0;
        assert!((batch.offset as f64 - expected).abs() < 3.0, "{batch:?}");
        if let Some(gap) = batch.gap {
            assert_eq!((gap.start, gap.end), (end, batch.offset));
            assert_eq!(gap.dropped, 0);
            found.push(gap);
        } else {
            assert_eq!(batch.offset, end);
        }
        end = batch.offset + samples.len() as u64;
    }
    assert_eq!(found.len(), 5);
    for (gap, pause) in found.iter().zip(pauses) {
        // Half a second each, where it was.
        let expected = 5_000 + (pause - start) * 48 / 1_000_000;
        assert!(gap.start.abs_diff(expected) <= 2, "{gap:?}, not {expected}");
        assert!((gap.end - gap.start).abs_diff(24_000) <= 2, "{gap:?}");
    }
    // Every sample is the tone at its own time, except next to a gap, where the filter hears one.
    let mut frames = 0;
    for (index, (batch, samples)) in heard.iter().enumerate() {
        let near = |i: Option<&(turnlilt_core::audio::Batch, Vec<f32>)>| {
            i.is_none_or(|(batch, _)| batch.gap.is_some())
        };
        if near(heard.get(index)) || near(heard.get(index + 1)) || near(heard.get(index + 2)) {
            continue;
        }
        for (i, sample) in samples.iter().enumerate() {
            let at = batch.host_time as f64 / 1e9 + i as f64 / 48_000.0;
            let expected = (TAU * Tone::HERTZ * (at % 1.0)).sin();
            assert!((f64::from(*sample) - expected).abs() < 0.02, "{batch:?}");
            frames += 1;
        }
    }
    assert!(frames > 250_000, "{frames}");
    // Six seconds, less what the filter of the last device still holds.
    let accepted = opened.gate.close().accepted;
    assert!((287_900..=288_000).contains(&accepted), "{accepted}");
}

#[test]
fn a_microphone_that_stays_away_is_only_looked_for_and_ends_after_ten_minutes() {
    let mac = Fake::new();
    let (mut microphone, _opened) = recording(&mac);
    mac.set(|mac| {
        (mac.alive, mac.connected) = (false, false);
        // Whatever becomes the default is not used.
        mac.default_input = Some("mic-2".into());
    });
    mac.notify(ALIVE);
    let start = last_batch(&microphone);
    let end = wait(&mut microphone, start, 700);
    assert_eq!(end, Some((600, EndCause::DeviceGone)));
    let mut calls = mac.take_calls();
    let looks = count(&calls, "find");
    assert!((1_100..=1_200).contains(&looks), "{looks}");
    calls.retain(|call| call != "find");
    assert_eq!(calls, MICROPHONE_CLOSE);
    assert_eq!(close(&mut microphone), Some(0));
}

#[test]
fn a_microphone_that_fails_every_time_ends_after_twelve_attempts() {
    // It cannot start, never delivers, or delivers once and stops.
    for works in [None, Some(false), Some(true)] {
        let mac = Fake::new();
        let (mut microphone, _opened) = recording(&mac);
        if works.is_none() {
            mac.set(|mac| mac.fails = vec![("start", Refusal::Other)]);
        }
        mac.notify(STOPPED);
        let start = clock::now();
        let mut opened = Vec::new();
        let end = (0..6_000).find_map(|tenths| {
            let now = start + tenths * SECOND / 10;
            let end = tick(&mut microphone, now);
            if count(&mac.take_calls(), "start") > 0 {
                opened.push(tenths);
                if works == Some(true) {
                    play(&mac, 0.5, 0);
                    assert_eq!(tick(&mut microphone, now), None);
                    assert_eq!(microphone.away(), None);
                    mac.notify(STOPPED);
                }
            }
            end
        });
        assert_eq!(end, Some(EndCause::Stopped), "{works:?}");
        assert_eq!(opened.len(), 12, "{works:?}: {opened:?}");
        let pauses: Vec<_> = opened.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(pauses[0] <= 6 || works == Some(false), "{pauses:?}");
        assert!(
            pauses[7..].iter().all(|p| (80..=90).contains(p)),
            "{pauses:?}"
        );
        assert_eq!(close(&mut microphone), Some(0));
    }
}

#[test]
fn a_release_that_fails_is_tried_again_before_anything_opens() {
    let mac = Fake::new();
    let (mut microphone, _opened) = recording(&mac);
    mac.set(|mac| mac.fails = vec![("destroy callback", Refusal::Other)]);
    mac.notify(STOPPED);
    let start = clock::now();
    assert!(!reopened(&mut microphone, start, 5));
    let calls = mac.take_calls();
    assert!(count(&calls, "destroy callback") > 1);
    for step in ["listen", "create callback", "start"] {
        assert_eq!(count(&calls, step), 0, "{step}");
    }
    mac.set(|mac| mac.fails.clear());
    assert!(reopened(&mut microphone, start + 5 * SECOND, 2));
    assert_eq!(count(&mac.take_calls(), "start"), 1);
}

/// A headset can change its rate twice in a row. The second time there is a pause before the next
/// attempt, and until then the device goes on with a rate that its ring does not have.
#[test]
fn a_lost_device_is_released_before_the_pause() {
    let mac = Fake::new();
    let (mut microphone, mut opened) = recording(&mac);
    mac.set(|mac| mac.format.rate = 24_000.0);
    mac.notify(RATE_CHANGED);
    assert!(reopened(&mut microphone, clock::now(), 2));
    play(&mac, 0.5, 0);
    assert_eq!((microphone.ended(), microphone.away()), (None, None));
    mac.take_calls();

    mac.set(|mac| mac.format.rate = 48_000.0);
    mac.notify(RATE_CHANGED);
    let now = clock::now();
    assert_eq!(microphone.ended_at(now), None);
    assert_eq!(microphone.away(), Some(EndCause::RateChanged));
    let mut stopped = false;
    for step in 1..=9 {
        assert_eq!(microphone.ended_at(now + step * SECOND / 50), None);
        stopped |= count(&mac.take_calls(), "stop") > 0;
        // The device calls back until it is stopped.
        if !stopped {
            play(&mac, 0.9, 480 * step);
        }
    }
    let loud = |(_, samples): &(_, Vec<f32>)| samples.iter().any(|s| *s > 0.7);
    assert!(!hear(&mut opened).iter().any(loud), "sound at a wrong rate");
    assert!(reopened(&mut microphone, now + SECOND, 2));
}

#[test]
fn the_first_sound_after_a_long_absence_does_not_forgive_the_attempts() {
    let mac = Fake::new();
    let (mut microphone, _opened) = recording(&mac);
    mac.set(|mac| (mac.alive, mac.connected) = (false, false));
    mac.notify(ALIVE);
    let start = clock::now();
    assert!(!reopened(&mut microphone, start, 200));
    mac.set(|mac| (mac.alive, mac.connected) = (true, true));
    assert!(reopened(&mut microphone, start + 200 * SECOND, 2));
    play(&mac, 0.5, 0);
    let back = start + 202 * SECOND;
    let input = microphone.parts.registration.as_ref().unwrap();
    input.heard_at(back);
    for later in 0..2 {
        assert_eq!(microphone.ended_at(back + later), None);
    }
    assert_eq!((microphone.away(), microphone.attempts), (None, 1));
}

#[test]
fn a_return_without_sound_does_not_extend_the_wait() {
    let mac = Fake::new();
    let (mut microphone, _opened) = recording(&mac);
    let gone = |mac: &mut Mac| (mac.alive, mac.connected) = (false, false);
    mac.set(gone);
    mac.notify(ALIVE);
    let start = clock::now();
    assert!(!reopened(&mut microphone, start, 500));
    mac.set(|mac| (mac.alive, mac.connected) = (true, true));
    assert!(reopened(&mut microphone, start + 500 * SECOND, 2));
    let input = microphone.parts.registration.as_ref().unwrap();
    input.heard_at(start + 502 * SECOND);
    mac.set(gone);
    mac.notify(ALIVE);
    let end = wait(&mut microphone, start + 502 * SECOND, 700);
    let (after, cause) = end.expect("an end");
    assert_eq!(cause, EndCause::DeviceGone);
    assert!((97..=99).contains(&after), "{after}");
}

#[test]
fn a_microphone_that_works_for_a_minute_may_be_lost_again_and_again() {
    let mac = Fake::new();
    let (mut microphone, _opened) = recording(&mac);
    let mut now = clock::now();
    for round in 0..30 {
        mac.notify(STOPPED);
        assert!(reopened(&mut microphone, now, 2), "{round}");
        play(&mac, 0.5, 0);
        assert_eq!(microphone.ended(), None);
        now = microphone.back_since;
        for second in [30, 61] {
            // The batches of the made-up device keep the real time.
            microphone.allowed = now + second * SECOND;
            let input = microphone.parts.registration.as_ref().unwrap();
            input.heard_at(now + second * SECOND);
            assert_eq!(microphone.ended_at(now + second * SECOND), None);
        }
        assert_eq!(microphone.attempts, 0, "{round}");
        now += 62 * SECOND;
    }
}

#[test]
fn a_permission_that_is_withdrawn_while_the_microphone_is_away_ends_it_without_a_question() {
    for connected in [false, true] {
        let mac = Fake::new();
        let (mut microphone, _opened) = recording(&mac);
        mac.set(|mac| (mac.alive, mac.connected) = (false, false));
        mac.notify(ALIVE);
        let start = clock::now();
        assert!(!reopened(&mut microphone, start, 5));
        mac.set(|mac| {
            mac.access = Access::Denied;
            mac.connected = connected;
        });
        mac.take_calls();
        let end = wait(&mut microphone, start + 5 * SECOND, 2);
        assert!(
            matches!(end, Some((_, EndCause::AccessLost { .. }))),
            "{end:?}"
        );
        assert_eq!(mac.take_calls(), [""; 0]);
    }
}

/// The rate can change between the look at it and the moment when changes are noticed.
#[test]
fn a_rate_that_changes_while_the_device_opens_is_noticed() {
    let mac = Fake::new();
    mac.set(|mac| mac.rate_at_listen = Some(16_000.0));
    let (mut microphone, _opened) = recording(&mac);
    assert_eq!(microphone.ended(), None);
    assert_eq!(microphone.away(), Some(EndCause::RateChanged));
    assert!(reopened(&mut microphone, clock::now(), 2));
    play(&mac, 0.5, 0);
    assert_eq!((microphone.ended(), microphone.away()), (None, None));
    assert_eq!(microphone.rate.to_bits(), 16_000_f64.to_bits());
}

#[test]
fn a_late_callback_delays_the_return_and_the_overloads_of_every_device_count() {
    let mac = Fake::new();
    let (mut microphone, mut opened) = recording(&mac);
    let first = mac.0.lock().unwrap().client;
    mac.notify(kAudioDeviceProcessorOverload);
    mac.set(|mac| mac.format.rate = 24_000.0);
    mac.notify(RATE_CHANGED);
    let start = clock::now();
    during_callback(first, || {
        for tenths in 0..10 {
            assert_eq!(microphone.ended_at(start + tenths * SECOND / 10), None);
        }
        assert_eq!(count(&mac.take_calls(), "start"), 0);
    });
    assert!(reopened(&mut microphone, start + SECOND, 10));
    // The old device is turned away.
    deliver(first as *mut _, &mut [0.9; 64], 0, clock::host_time());
    mac.notify(kAudioDeviceProcessorOverload);
    mac.set(|mac| mac.format.rate = 16_000.0);
    mac.notify(RATE_CHANGED);
    play(&mac, 0.5, 0);
    assert_eq!(microphone.ended(), None);
    assert!(reopened(&mut microphone, clock::now(), 10));
    mac.notify(kAudioDeviceProcessorOverload);
    let loud = |(_, samples): &(_, Vec<f32>)| samples.iter().any(|s| *s > 0.8);
    assert!(!hear(&mut opened).iter().any(loud));
    assert_eq!(close(&mut microphone), Some(3));
}

#[test]
fn the_worker_tells_when_the_microphone_is_away_and_when_it_is_back() {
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
    mac.take_calls();
    mac.notify(STOPPED);
    assert_eq!(next(&received), "Away(Some(Stopped))");
    let limit = std::time::Instant::now() + WAIT;
    while count(&mac.take_calls(), "start") == 0 {
        assert!(std::time::Instant::now() < limit, "never opened again");
        thread::sleep(Duration::from_millis(5));
    }
    play(&mac, 0.5, 0);
    assert_eq!(next(&received), "Away(None)");
    play(&mac, 0.5, 480);
    assert_eq!(gate.close().accepted, 960);
    input.close();
    assert_eq!(next(&received), "Closed(0)");
}
