use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::thread;

use turnlilt_core::audio::{Consumer, Cutoff, Gap, Gate, audio_port};

use super::*;
use crate::synthetic::deliver;

const RATE: u32 = 8_000;

fn input() -> (Registration, Consumer, Gate) {
    let (producer, consumer, gate) = audio_port(RATE).unwrap();
    gate.open();
    (
        Registration::new(producer, RATE).expect("a free slot"),
        consumer,
        gate,
    )
}

/// The channels and samples of one buffer.
type Buffer<'a> = (u32, &'a [f32]);

/// Calls back with these buffers.
fn call(client: *mut c_void, buffers: &[Buffer], change: impl FnOnce(&mut AudioTimeStamp)) {
    #[repr(C)]
    struct List {
        count: u32,
        buffers: [AudioBuffer; 3],
    }
    let empty = AudioBuffer {
        mNumberChannels: 0,
        mDataByteSize: 0,
        mData: ptr::null_mut(),
    };
    let mut list = List {
        count: buffers.len() as u32,
        buffers: [empty; 3],
    };
    for (buffer, (channels, samples)) in list.buffers.iter_mut().zip(buffers) {
        buffer.mNumberChannels = *channels;
        buffer.mDataByteSize = size_of_val(*samples) as u32;
        buffer.mData = samples.as_ptr().cast_mut().cast();
    }
    // SAFETY: a time stamp is plain numbers.
    let mut time: AudioTimeStamp = unsafe { std::mem::zeroed() };
    time.mFlags = AudioTimeStampFlags::SampleHostTimeValid;
    change(&mut time);
    let (list, time) = (NonNull::from(&mut list).cast(), NonNull::from(&mut time));
    // SAFETY: everything outlives the call, and each test calls from one thread.
    unsafe { io_proc(0, time, list, time, list, time, client) };
}

#[test]
fn every_shape_of_buffer_becomes_mono() {
    let (left, right) = ([1.0, 2.0, 3.0], [3.0, 6.0, 9.0]);
    let six = [1.0, 9.0, 9.0, 9.0, 9.0, 9.0, 2.0, 9.0, 9.0, 9.0, 9.0, 9.0];
    let cases: [(&str, &[Buffer], &[f32]); 8] = [
        ("one channel", &[(1, &left)], &left),
        ("two channels", &[(2, &[1.0, 3.0, 2.0, 6.0])], &[2.0, 4.0]),
        ("two streams", &[(1, &left), (1, &right)], &[2.0, 4.0, 6.0]),
        ("six channels", &[(6, &six)], &[1.0, 2.0]),
        (
            "three streams",
            &[(1, &left), (1, &right), (1, &right)],
            &left,
        ),
        (
            "streams of other lengths",
            &[(1, &left), (1, &right[..2])],
            &left,
        ),
        ("a partial last frame of six", &[(6, &six[..8])], &[1.0]),
        ("a partial last frame", &[(2, &[1.0, 3.0, 5.0])], &[2.0]),
    ];
    for (name, buffers, expected) in cases {
        let (input, mut consumer, _gate) = input();
        call(input.client(), buffers, |_| {});
        let mut samples = Vec::new();
        assert!(consumer.read(&mut samples).is_some(), "{name}");
        assert_eq!(samples, expected, "{name}");
    }
}

#[test]
fn times_are_converted_and_kept() {
    let (input, mut consumer, _gate) = input();
    let host_time = clock::host_time();
    call(input.client(), &[(1, &[0.0; 4])], |time| {
        time.mSampleTime = 96_000.0;
        time.mHostTime = host_time;
    });
    let batch = consumer.read(&mut Vec::new()).unwrap();
    assert_eq!(batch.offset, 96_000);
    assert_eq!(batch.host_time, clock::nanoseconds(host_time));
}

#[test]
fn a_buffer_without_data_is_a_gap_and_never_silence() {
    let (input, mut consumer, gate) = input();
    call(input.client(), &[(1, &[0.5; 8])], |_| {});
    let mut list = AudioBufferList {
        mNumberBuffers: 1,
        mBuffers: [AudioBuffer {
            mNumberChannels: 1,
            mDataByteSize: 32,
            mData: ptr::null_mut(),
        }],
    };
    // SAFETY: a time stamp is plain numbers.
    let mut time: AudioTimeStamp = unsafe { std::mem::zeroed() };
    time.mFlags = AudioTimeStampFlags::SampleHostTimeValid;
    time.mSampleTime = 8.0;
    let (list, time) = (NonNull::from(&mut list), NonNull::from(&mut time));
    // SAFETY: everything outlives the call.
    unsafe { io_proc(0, time, list, time, list, time, input.client()) };
    let expected = Gap {
        start: 8,
        end: 16,
        dropped: 8,
    };
    assert_eq!(gate.close().tail, Some(expected));
    let mut samples = Vec::new();
    consumer.read(&mut samples).unwrap();
    assert_eq!(samples, [0.5; 8]);
}

#[test]
fn callbacks_without_usable_times_or_buffers_are_ignored() {
    let (input, _consumer, gate) = input();
    let buffer: &[Buffer] = &[(1, &[0.0; 8])];
    call(input.client(), &[], |_| {});
    call(input.client(), &[(0, &[0.0; 8])], |_| {});
    call(input.client(), buffer, |time| time.mSampleTime = -8.0);
    call(input.client(), buffer, |time| time.mSampleTime = f64::NAN);
    call(input.client(), buffer, |time| {
        time.mFlags = AudioTimeStampFlags::SampleTimeValid;
    });
    let nothing = Cutoff {
        accepted: 0,
        tail: None,
    };
    assert_eq!(gate.close(), nothing);
}

#[test]
fn a_callback_never_uses_the_heap() {
    let (_, control) = heap::calls(|| drop(std::hint::black_box(Box::new(1))));
    assert_eq!(
        control, 2,
        "the counter sees one allocation and one release"
    );
    let (input, _consumer, gate) = input();
    let mut samples = [0.5; 512];
    let ((), calls) = heap::calls(|| {
        // The ring takes 156 of these. The rest is dropped.
        for index in 0..400 {
            deliver(input.client(), &mut samples, index * 512, index);
        }
        call(input.client(), &[(2, &[0.5; 512])], |time| {
            time.mSampleTime = 1e6
        });
        let cutoff = gate.close();
        assert_eq!(cutoff.accepted, 156 * 512);
        assert_eq!(cutoff.tail.map(|tail| tail.dropped), Some(244 * 512 + 256));
        deliver(input.client(), &mut samples, 2_000_000, 0);
        input.release_fully();
        deliver(input.client(), &mut samples, 3_000_000, 0);
    });
    // Releasing the producer frees nothing yet, because the gate still holds the ring.
    assert_eq!(calls, 0);
}

#[test]
fn a_late_callback_never_reaches_a_later_input() {
    // Another test can take the slot in between and keep it. Then this begins again with another slot.
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let (stale, (input, _consumer, gate)) = loop {
        let (old, _old_consumer, _old_gate) = input();
        let stale = old.client();
        drop(old);
        let later = input();
        if later.0.client() as usize % SLOTS == stale as usize % SLOTS {
            break (stale, later);
        }
        assert!(std::time::Instant::now() < end, "the slot is used again");
    };
    for client in [stale, ptr::null_mut(), usize::MAX as *mut c_void] {
        call(client, &[(1, &[0.5; 8])], |_| {});
    }
    assert_eq!(gate.close().accepted, 0);
    assert_ne!(input.client(), stale);
}

/// Releases inputs while a callback writes to them, as a device that stops late would.
#[test]
fn an_input_released_during_a_callback_is_freed_later() {
    let client = AtomicU64::new(0);
    let calls = AtomicU64::new(0);
    let done = AtomicBool::new(false);
    let mut busy = 0;
    thread::scope(|scope| {
        scope.spawn(|| {
            let samples = [0.5; 4_096];
            while !done.load(Ordering::SeqCst) {
                let client = client.load(Ordering::SeqCst) as usize as *mut c_void;
                let offset = calls.fetch_add(1, Ordering::SeqCst) * 4_096;
                call(client, &[(1, &samples)], |time| {
                    time.mSampleTime = offset as f64
                });
            }
        });
        // Ends the callback thread, also when an assertion fails.
        struct Finish<'a>(&'a AtomicBool);
        impl Drop for Finish<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let _finish = Finish(&done);
        for _ in 0..1_000 {
            let (input, _consumer, gate) = input();
            client.store(input.client() as usize as u64, Ordering::SeqCst);
            let start = calls.load(Ordering::SeqCst);
            while calls.load(Ordering::SeqCst) < start + 3 {
                thread::yield_now();
            }
            assert!(gate.close().accepted > 0);
            while !input.release() {
                busy += 1;
            }
        }
    });
    assert!(busy > 0, "no release ever met a callback");
}

/// A panic would unwind into Core Audio.
#[test]
fn a_buffer_that_is_too_short_is_refused_without_a_panic() {
    let (input, mut consumer, gate) = input();
    for channels in [1, 2, 6, u32::MAX] {
        let shorter = [0.5; 5];
        for length in 0..(channels as usize).min(6) {
            call(
                input.client(),
                &[(channels, &shorter[..length.min(5)])],
                |_| {},
            );
            call(
                input.client(),
                &[(channels, &[]), (channels, &shorter)],
                |_| {},
            );
        }
    }
    for time in [f64::MAX, f64::INFINITY, 1.8e19] {
        call(input.client(), &[(2, &[0.5; 8])], |stamp| {
            stamp.mSampleTime = time;
            stamp.mHostTime = u64::MAX;
        });
    }
    input.release_fully();
    gate.close();
    while consumer.read(&mut Vec::new()).is_some() {}
}

#[test]
fn a_panic_during_a_callback_still_leaves_the_slot() {
    let (input, _consumer, _gate) = input();
    let token = input.client() as usize as u64;
    let result = std::panic::catch_unwind(|| enter(token, |_| panic!("planted")));
    assert!(result.is_err());
    input.release_fully();
}

#[test]
fn batches_without_time_or_data_do_not_count_as_callbacks() {
    let (input, _consumer, _gate) = input();
    let registered = input.last_callback();
    let buffer: &[Buffer] = &[(1, &[0.5; 8])];
    call(input.client(), buffer, |time| {
        time.mFlags = AudioTimeStampFlags(0)
    });
    call(input.client(), buffer, |time| time.mSampleTime = f64::NAN);
    call(input.client(), &[], |_| {});
    call(input.client(), &[(2, &[])], |_| {});
    assert_eq!(input.last_callback(), registered);
    call(input.client(), buffer, |_| {});
    assert!(input.last_callback() > registered);
}

#[test]
fn only_a_lasting_step_back_means_that_the_frames_restarted() {
    let (input, _consumer, _gate) = input();
    let batch = |frame: u32| {
        call(input.client(), &[(1, &[0.5; 8])], |time| {
            time.mSampleTime = f64::from(frame);
        });
        input.take_signals()
    };
    // One batch overlaps by a frame, and the next fits again.
    let frames = [100, 108, 115, 123, 131];
    assert_eq!(frames.map(batch), [0; 5]);
    assert_eq!(batch(0), 0);
    assert_eq!(batch(8), signal::FRAMES_RESTARTED);
}

#[test]
fn a_batch_that_begins_inside_the_last_one_is_behind() {
    let (input, _consumer, _gate) = input();
    // Each begins after the start of the first batch, but before its end.
    for (frame, expected) in [(100, 0), (104, 0), (107, signal::FRAMES_RESTARTED)] {
        call(input.client(), &[(1, &[0.5; 8])], |time| {
            time.mSampleTime = f64::from(frame);
        });
        assert_eq!(input.take_signals(), expected, "{frame}");
    }
}

#[test]
fn a_reused_slot_knows_nothing_of_the_frames_before() {
    // More than there are slots, so that some are used again.
    for _ in 0..=2 * SLOTS {
        let (input, _consumer, _gate) = input();
        for frame in [0, 8, 1_000_000] {
            call(input.client(), &[(1, &[0.5; 8])], |time| {
                time.mSampleTime = f64::from(frame);
            });
            assert_eq!(input.take_signals(), 0, "{frame}");
        }
        input.release_fully();
    }
}

#[test]
fn only_a_sample_that_is_not_zero_counts_as_sound() {
    let input = Registration::listener().expect("a free slot");
    let before = input.last_sound();
    let mut silence = [0.0; 512];
    silence[7] = -0.0;
    call(input.client(), &[(1, &silence)], |_| {});
    call(input.client(), &[], |_| {});
    assert_eq!(input.last_sound(), before);
    assert!(input.last_callback() >= before);
    silence[511] = f32::MIN_POSITIVE;
    call(input.client(), &[(1, &[0.0; 512]), (1, &silence)], |_| {});
    assert!(input.last_sound() > before);
}

#[test]
fn the_signal_is_quiet_and_continuous_on_every_channel() {
    let input = Registration::listener().expect("a free slot");
    // SAFETY: a time stamp is plain numbers.
    let mut time: AudioTimeStamp = unsafe { std::mem::zeroed() };
    let mut played = Vec::new();
    for batch in 0..4 {
        time.mSampleTime = f64::from(batch) * 100.0;
        let mut samples = [0.0_f32; 200];
        let mut list = AudioBufferList {
            mNumberBuffers: 1,
            mBuffers: [AudioBuffer {
                mNumberChannels: 2,
                mDataByteSize: size_of_val(&samples) as u32,
                mData: samples.as_mut_ptr().cast(),
            }],
        };
        let (list, time) = (NonNull::from(&mut list), NonNull::from(&mut time));
        // SAFETY: everything outlives the call.
        unsafe { play_signal(0, time, list, time, list, time, input.client()) };
        played.extend(samples.chunks(2).map(|frame| {
            assert_eq!(frame[0], frame[1]);
            frame[0]
        }));
    }
    assert!(input.delivers());
    for (frame, sample) in played.iter().enumerate() {
        let expected = if frame / 24 % 2 == 0 { 1e-4 } else { -1e-4 };
        assert_eq!(*sample, expected, "{frame}");
    }
}
