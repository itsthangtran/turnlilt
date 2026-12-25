//! Runs the ring under loom, which tries every order of the threads' atomic operations that the
//! memory model allows, within the bound below.
//!
//! It cannot show a load that sees a later store. The pair of orderings on `read_frames` and
//! `read_records` prevents exactly that, so no test fails without it.
//!
//!   RUSTFLAGS="--cfg loom" cargo test --release -p turnlilt-core --lib audio::

use std::sync::Arc;
use std::sync::atomic::{AtomicU32 as Count, Ordering::Relaxed};

use loom::thread;

use super::{Gate, Producer, Push, port};

/// Pushes batches whose samples are their offsets, and returns the accepted and dropped frames.
fn produce(mut producer: Producer, batches: &[u64], first: u64) -> (u64, u64) {
    let (mut offset, mut accepted, mut dropped) = (first, 0, 0);
    for &frames in batches {
        let samples: Vec<f32> = (offset..offset + frames).map(|at| at as f32).collect();
        match producer.push(samples, offset, offset * 10) {
            Push::Accepted => accepted += frames,
            Push::Dropped => dropped += frames,
            Push::Refused => {}
        }
        offset += frames;
    }
    (accepted, dropped)
}

/// Checks each model run and returns how many runs saw frames refused, dropped before an accepted
/// batch, and dropped at the end.
fn explore(capacity: usize, batches: &'static [u64], open_late: bool) -> [u32; 3] {
    let seen = Arc::new([const { Count::new(0) }; 3]);
    let counts = Arc::clone(&seen);
    let mut model = loom::model::Builder::new();
    model.preemption_bound = Some(4);
    model.check(move || {
        let (producer, mut consumer, gate) = port(capacity, capacity);
        if !open_late {
            gate.open();
        }
        let callback = thread::spawn(move || produce(producer, batches, 5));
        let stop = thread::spawn(move || {
            if open_late {
                gate.open();
            }
            (gate.close(), gate)
        });

        let mut samples = Vec::new();
        let (mut frames, mut dropped, mut next) = (0, 0, None);
        let mut read = |consumer: &mut super::Consumer| {
            while let Some(batch) = consumer.read(&mut samples) {
                let expected: Vec<f32> = (0..samples.len())
                    .map(|at| (batch.offset + at as u64) as f32)
                    .collect();
                assert_eq!(samples, expected, "a batch arrives whole and unmixed");
                assert_eq!(batch.host_time, batch.offset * 10);
                let start = next.unwrap_or(batch.offset);
                assert_eq!(batch.gap.map_or(batch.offset, |gap| gap.start), start);
                assert_eq!(batch.gap.map_or(batch.offset, |gap| gap.end), batch.offset);
                if let Some(gap) = batch.gap {
                    assert_eq!(gap.dropped, gap.end - gap.start);
                    counts[1].fetch_add(1, Relaxed);
                    dropped += gap.dropped;
                }
                frames += samples.len() as u64;
                next = Some(batch.offset + samples.len() as u64);
            }
        };
        read(&mut consumer);

        let (cutoff, gate): (_, Gate) = stop.join().unwrap();
        let while_running = gate.close();
        let (accepted, lost) = callback.join().unwrap();
        read(&mut consumer);
        assert_eq!(while_running, cutoff, "the cutoff is frozen");
        assert_eq!(consumer.finished(), Some(cutoff));
        assert_eq!(
            accepted, cutoff.accepted,
            "nothing is accepted after the cutoff"
        );
        assert_eq!(frames, accepted, "every accepted frame is read");
        if let Some(tail) = cutoff.tail {
            assert_eq!(tail.dropped, tail.end - tail.start);
            assert!(next.is_none_or(|next| next == tail.start));
            counts[2].fetch_add(1, Relaxed);
            dropped += tail.dropped;
        }
        assert_eq!(dropped, lost, "every drop is reported once");
        if accepted + lost < batches.iter().sum() {
            counts[0].fetch_add(1, Relaxed);
        }
    });
    [0, 1, 2].map(|at| seen[at].load(Relaxed))
}

#[test]
fn stop_against_a_ring_that_overflows() {
    let [refused, gaps, tails] = explore(2, &[1, 1, 1, 1], false);
    assert!(
        refused > 0 && gaps > 0 && tails > 0,
        "{refused} {gaps} {tails}"
    );
}

#[test]
fn stop_against_batches_that_wrap() {
    let [refused, gaps, tails] = explore(3, &[2, 2, 1], false);
    assert!(
        refused > 0 && gaps > 0 && tails > 0,
        "{refused} {gaps} {tails}"
    );
}

#[test]
fn a_gate_that_opens_and_closes_during_a_push() {
    let [refused, _, _] = explore(2, &[1, 1], true);
    assert!(refused > 0);
}
