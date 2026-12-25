use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;

use super::*;

/// The sample that belongs to a frame. `f32` holds these integers exactly.
fn sample(frame: u64) -> f32 {
    (frame % (1 << 24)) as f32
}

fn batch(offset: u64, frames: u64) -> Vec<f32> {
    (offset..offset + frames).map(sample).collect()
}

fn push(producer: &mut Producer, offset: u64, frames: u64) -> Push {
    producer.push(&batch(offset, frames), offset, offset * 3)
}

const fn gap(start: u64, end: u64, dropped: u64) -> Option<Gap> {
    Some(Gap {
        start,
        end,
        dropped,
    })
}

#[test]
fn rates_outside_the_range_are_refused() {
    for rate in [0, 7_999, 192_001, u32::MAX] {
        let error = audio_port(rate).err().expect("refused");
        assert_eq!(error.code(), ErrorCode::RequestInvalid);
    }
    assert!(audio_port(8_000).is_ok());
}

#[test]
fn ten_seconds_fit_at_the_device_rate_and_the_next_batch_does_not() {
    for (rate, frames) in [(48_000, 512), (48_000, 128), (16_000, 160)] {
        let (mut producer, _consumer, gate) = audio_port(rate).unwrap();
        gate.open();
        let whole = u64::from(rate) * 10 / frames;
        for index in 0..whole {
            assert_eq!(push(&mut producer, index * frames, frames), Push::Accepted);
        }
        assert_eq!(push(&mut producer, whole * frames, frames), Push::Dropped);
    }
}

#[test]
fn frames_before_the_gate_opens_are_not_kept_and_leave_no_gap() {
    let (mut producer, mut consumer, gate) = port(8, 8);
    assert_eq!(push(&mut producer, 0, 4), Push::Refused);
    gate.open();
    assert_eq!(push(&mut producer, 4, 4), Push::Accepted);
    let mut samples = Vec::new();
    assert_eq!(
        consumer.read(&mut samples),
        Some(Batch {
            offset: 4,
            host_time: 12,
            gap: None
        })
    );
    assert_eq!(samples, batch(4, 4));
    assert_eq!(consumer.read(&mut samples), None);
    assert_eq!(consumer.finished(), None, "the gate is still open");
}

#[test]
fn a_full_ring_drops_whole_batches_and_reports_one_exact_gap() {
    let (mut producer, mut consumer, gate) = port(8, 8);
    gate.open();
    assert_eq!(push(&mut producer, 100, 3), Push::Accepted);
    assert_eq!(push(&mut producer, 103, 3), Push::Accepted);
    assert_eq!(push(&mut producer, 106, 3), Push::Dropped, "two frames fit");
    assert_eq!(push(&mut producer, 109, 3), Push::Dropped);
    let mut samples = Vec::new();
    consumer.read(&mut samples).unwrap();
    // The device also skipped three frames, 112 to 114.
    assert_eq!(push(&mut producer, 115, 4), Push::Accepted);
    assert_eq!(consumer.read(&mut samples).unwrap().gap, None);
    let after = consumer.read(&mut samples).unwrap();
    assert_eq!((after.offset, after.gap), (115, gap(106, 115, 6)));
    assert_eq!(samples, batch(115, 4), "the batch wraps around the end");
    assert_eq!(push(&mut producer, 119, 1), Push::Accepted);
    assert_eq!(consumer.read(&mut samples).unwrap().gap, None);
}

#[test]
fn a_jump_in_the_source_is_a_gap_without_drops() {
    let (mut producer, mut consumer, gate) = port(8, 8);
    gate.open();
    push(&mut producer, 0, 2);
    push(&mut producer, 10, 2);
    let mut samples = Vec::new();
    consumer.read(&mut samples).unwrap();
    assert_eq!(consumer.read(&mut samples).unwrap().gap, gap(2, 10, 0));
}

#[test]
fn repeated_or_impossible_frames_are_never_accepted() {
    let (mut producer, _consumer, gate) = port(8, 8);
    gate.open();
    assert_eq!(push(&mut producer, 10, 4), Push::Accepted);
    assert_eq!(push(&mut producer, 12, 4), Push::Dropped, "it overlaps");
    assert_eq!(producer.push(&[], 14, 0), Push::Refused);
    assert_eq!(producer.push(&[0.0; 2], u64::MAX - 1, 0), Push::Refused);
    assert_eq!(gate.close().tail, gap(14, 16, 4));
}

#[test]
fn a_batch_larger_than_the_ring_is_dropped() {
    let (mut producer, _consumer, gate) = port(8, 8);
    gate.open();
    assert_eq!(push(&mut producer, 40, 9), Push::Dropped);
    let end = Cutoff {
        accepted: 0,
        tail: gap(40, 49, 9),
    };
    assert_eq!(gate.close(), end);
}

#[test]
fn many_small_batches_run_out_of_records_not_of_correctness() {
    let (mut producer, mut consumer, gate) = port(8, 2);
    gate.open();
    push(&mut producer, 0, 1);
    push(&mut producer, 1, 1);
    assert_eq!(push(&mut producer, 2, 1), Push::Dropped);
    consumer.read(&mut Vec::new()).unwrap();
    assert_eq!(push(&mut producer, 3, 1), Push::Accepted);
}

#[test]
fn the_cutoff_never_changes_and_the_gate_never_reopens() {
    let (mut producer, mut consumer, gate) = port(4, 4);
    gate.open();
    push(&mut producer, 0, 3);
    push(&mut producer, 3, 3);
    let cutoff = gate.close();
    let expected = Cutoff {
        accepted: 3,
        tail: gap(3, 6, 3),
    };
    assert_eq!(cutoff, expected);
    gate.open();
    assert_eq!(push(&mut producer, 6, 1), Push::Refused);
    assert_eq!(producer.drop_batch(1, 6), Push::Refused);
    assert_eq!(gate.close(), cutoff);
    assert_eq!(consumer.finished(), None, "three frames are unread");
    consumer.read(&mut Vec::new()).unwrap();
    assert_eq!(consumer.finished(), Some(cutoff));
}

#[test]
fn a_gate_closed_before_it_opened_accepts_nothing() {
    let (mut producer, consumer, gate) = port(4, 4);
    gate.close();
    gate.open();
    assert_eq!(push(&mut producer, 0, 1), Push::Refused);
    let empty = Cutoff {
        accepted: 0,
        tail: None,
    };
    assert_eq!(consumer.finished(), Some(empty));
}

/// SplitMix64.
fn random(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Stops 200 times while a callback pushes as fast as it can. In half of the runs nothing reads
/// until after the Stop, so the ring is full.
#[test]
fn two_hundred_seeded_stops_account_for_every_frame() {
    let mut state = 20_261_225;
    for run in 0..200 {
        let reads_while_running = run % 2 == 0;
        let (mut producer, mut consumer, gate) = port(4_096, 64);
        gate.open();
        let stopped = AtomicBool::new(false);
        let batches = AtomicU64::new(0);
        let stop_after = 40 + random(&mut state) % 400;
        let mut seed = random(&mut state);
        thread::scope(|scope| {
            let callback = scope.spawn(|| {
                let (mut offset, mut accepted, mut dropped) = (0, 0, 0);
                let mut after_stop = 0;
                while after_stop < 5 {
                    // Read before the push, so a push that starts after Stop returned must fail.
                    let was_stopped = stopped.load(Ordering::SeqCst);
                    let frames = 1 + random(&mut seed) % 512;
                    match push(&mut producer, offset, frames) {
                        Push::Accepted => accepted += frames,
                        Push::Dropped => dropped += frames,
                        Push::Refused => {}
                    }
                    if was_stopped {
                        after_stop += 1;
                    }
                    offset += frames;
                    batches.fetch_add(1, Ordering::SeqCst);
                }
                (accepted, dropped)
            });
            let stop = scope.spawn(|| {
                while batches.load(Ordering::SeqCst) < stop_after {
                    std::hint::spin_loop();
                }
                let cutoff = gate.close();
                stopped.store(true, Ordering::SeqCst);
                cutoff
            });
            let mut samples = Vec::new();
            let (mut read, mut reported, mut next) = (0, 0, 0);
            let cutoff = loop {
                if !reads_while_running && !stopped.load(Ordering::SeqCst) {
                    thread::yield_now();
                    continue;
                }
                if let Some(found) = consumer.read(&mut samples) {
                    let length = samples.len() as u64;
                    assert_eq!(samples, batch(found.offset, length), "run {run}");
                    let missing = found.offset - next;
                    assert_eq!(
                        found.gap,
                        gap(next, found.offset, missing).filter(|_| missing > 0),
                        "run {run}"
                    );
                    reported += missing;
                    read += length;
                    next = found.offset + length;
                } else if let Some(cutoff) = consumer.finished() {
                    break cutoff;
                }
            };
            let (accepted, dropped) = callback.join().unwrap();
            assert_eq!(cutoff, stop.join().unwrap(), "run {run}");
            assert_eq!(
                (read, accepted),
                (cutoff.accepted, cutoff.accepted),
                "run {run}"
            );
            if let Some(tail) = cutoff.tail {
                assert_eq!((tail.start, tail.end), (next, next + tail.dropped));
                reported += tail.dropped;
            }
            assert_eq!(reported, dropped, "run {run}");
            assert!(
                reads_while_running || dropped > 0,
                "run {run} never filled the ring"
            );
        });
    }
}
