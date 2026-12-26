//! The transport limits of S02 (plans/261215-1455-turnlilt/phase-01-s02-recording.md), measured on
//! the path that the app uses: callback, ring, reader. A measurement needs a quiet Mac, so this
//! runs only on request, and one round prints one line:
//!
//!   cargo test --release -p turnlilt-capture-macos --features measurement --lib -- --nocapture --exact \
//!     acceptance::acceptance
//!
//! The short round and the callback tests also run under Address Sanitizer. It replaces the heap that
//! one test counts, and it makes page faults all the time, which another one counts:
//!
//!   RUSTC_BOOTSTRAP=1 RUSTFLAGS=-Zsanitizer=address cargo test --release \
//!     --target aarch64-apple-darwin -p turnlilt-capture-macos --lib -- --skip never_uses_the_heap \
//!     --skip the_ring_is_in_memory
//!
//! A round counts only if the Mac was at most 15% busy just before and just after it, and other
//! processes used at most 15% on average during it.

#![cfg_attr(
    not(feature = "measurement"),
    allow(dead_code, reason = "only a measurement uses all of it")
)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use turnlilt_core::audio::{Consumer, Cutoff, Gap, Gate, audio_port};

use crate::callback::{Registration, heap};
use crate::clock;
use crate::synthetic::deliver;

const RATE: u32 = 48_000;
const RING: u64 = RATE as u64 * 10;

const P999: Duration = Duration::from_micros(50);
const LONGEST: Duration = Duration::from_millis(1);
const STOP: Duration = Duration::from_millis(10);
const BUSY: f64 = 15.0;

/// SplitMix64.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % limit
    }
}

/// Names the source by its sign and the frame by its value, exactly for 174 seconds.
fn sample(source: usize, frame: u64) -> f32 {
    let value = (frame % (1 << 23) + 1) as f32;
    if source == 0 { value } else { -value }
}

#[derive(Clone, Copy)]
enum Pace {
    /// One callback per period, like a device.
    Real,
    /// A seeded pause of up to 10 µs between callbacks, to meet a Stop inside one.
    Fast(u64),
}

#[derive(Default)]
struct Progress {
    begun: AtomicU64,
    done: AtomicU64,
    finish: AtomicBool,
    heap_calls: AtomicU64,
}

/// One source with its callback thread, and a reader that checks every sample.
struct Source {
    id: usize,
    frames: u64,
    input: Arc<Registration>,
    consumer: Consumer,
    gate: Gate,
    progress: Arc<Progress>,
    /// Returns how long each callback took.
    thread: Option<JoinHandle<Vec<Duration>>>,
    samples: Vec<f32>,
    next: u64,
    accepted: u64,
    dropped: u64,
    gaps: Vec<Gap>,
    deepest: u64,
}

impl Source {
    fn start(id: usize, frames: u64, pace: Pace) -> Self {
        let (producer, consumer, gate) = audio_port(RATE).unwrap();
        gate.open();
        let input = Arc::new(Registration::new(producer, RATE).expect("a free slot"));
        let progress = Arc::new(Progress::default());
        let thread = thread::spawn({
            let (input, progress) = (Arc::clone(&input), Arc::clone(&progress));
            move || call_back(id, frames, pace, &input, &progress)
        });
        Self {
            id,
            frames,
            input,
            consumer,
            gate,
            progress,
            thread: Some(thread),
            samples: Vec::new(),
            next: 0,
            accepted: 0,
            dropped: 0,
            gaps: Vec::new(),
            deepest: 0,
        }
    }

    fn done(&self) -> u64 {
        self.progress.done.load(Ordering::SeqCst)
    }

    /// Reads what waits. The source never skips a frame, so everything that is missing was dropped.
    fn drain(&mut self) {
        let before = self.accepted;
        while let Some(batch) = self.consumer.read(&mut self.samples) {
            assert!(
                self.samples
                    .iter()
                    .zip(batch.offset..)
                    .all(|(value, frame)| { *value == sample(self.id, frame) })
            );
            assert_eq!(batch.host_time, clock::nanoseconds(batch.offset));
            let missing = batch.offset - self.next;
            let expected = (missing > 0).then_some(Gap {
                start: self.next,
                end: batch.offset,
                dropped: missing,
            });
            assert_eq!(batch.gap, expected, "a gap is exact");
            self.gaps.extend(batch.gap);
            self.dropped += missing;
            self.next = batch.offset + self.samples.len() as u64;
            self.accepted += self.samples.len() as u64;
        }
        self.deepest = self.deepest.max(self.accepted - before);
    }

    /// Stops while callbacks go on, and accounts for every frame that was offered. Returns how long
    /// the Stop took and the callback times.
    fn stop(&mut self) -> (Duration, Vec<Duration>) {
        let done = self.done();
        let start = Instant::now();
        let cutoff = self.gate.close();
        let took = start.elapsed();
        let begun = self.progress.begun.load(Ordering::SeqCst);
        let thread = self.thread.take().unwrap();
        // A thread that failed ends without more callbacks, and `join` reports it.
        while self.done() < begun + 2 && !thread.is_finished() {
            thread::yield_now();
        }
        self.progress.finish.store(true, Ordering::SeqCst);
        let durations = thread.join().unwrap();
        self.drain();
        assert_eq!(self.consumer.finished(), Some(cutoff));
        assert_eq!(self.gate.close(), cutoff, "the cutoff is frozen");
        let Cutoff { accepted, tail } = cutoff;
        assert_eq!(accepted, self.accepted);
        let mut end = self.next;
        if let Some(tail) = tail {
            assert_eq!((tail.start, tail.dropped), (end, tail.end - end));
            self.dropped += tail.dropped;
            end = tail.end;
        }
        // Every callback that returned before the Stop counts, and none that began after it.
        assert!(
            end >= done * self.frames,
            "a frame before the cutoff is missing"
        );
        assert!(
            end <= begun * self.frames,
            "a frame after the cutoff was accepted"
        );
        assert_eq!(end % self.frames, 0, "batches are whole");
        assert_eq!(
            end,
            self.accepted + self.dropped,
            "every frame is accounted for"
        );
        (took, durations)
    }
}

fn call_back(
    id: usize,
    frames: u64,
    pace: Pace,
    input: &Registration,
    progress: &Progress,
) -> Vec<Duration> {
    let period = Duration::from_nanos(frames * 1_000_000_000 / u64::from(RATE));
    let is_realtime = clock::make_realtime(period);
    assert!(is_realtime || matches!(pace, Pace::Fast(_)));
    let mut samples = vec![0.0; frames as usize];
    let mut durations = Vec::with_capacity(if matches!(pace, Pace::Real) {
        100_000
    } else {
        0
    });
    let start = clock::now();
    let mut random = Random(if let Pace::Fast(seed) = pace { seed } else { 0 });
    for index in 0.. {
        if progress.finish.load(Ordering::SeqCst) {
            break;
        }
        let offset = index * frames;
        for (value, frame) in samples.iter_mut().zip(offset..) {
            *value = sample(id, frame);
        }
        match pace {
            Pace::Real => {
                let due = start + (index + 1) * period.as_nanos() as u64;
                clock::wait_until(clock::host_time_at(due));
            }
            Pace::Fast(_) => {
                let until = clock::now() + random.below(10_000);
                while clock::now() < until {
                    std::hint::spin_loop();
                }
            }
        }
        progress.begun.store(index + 1, Ordering::SeqCst);
        let (took, calls) = heap::calls(|| {
            let before = clock::host_time();
            deliver(input.client(), &mut samples, offset, offset);
            clock::nanoseconds(clock::host_time() - before)
        });
        progress.heap_calls.fetch_add(calls, Ordering::Relaxed);
        if durations.len() < durations.capacity() {
            durations.push(Duration::from_nanos(took));
        }
        progress.done.store(index + 1, Ordering::SeqCst);
    }
    durations
}

struct Round {
    passed: bool,
    heap_calls: u64,
    slowest_stop: Duration,
    deepest: u64,
}

impl Round {
    fn limit(&mut self, name: &str, holds: bool) {
        if !holds {
            self.passed = false;
            print!(" | BROKEN: {name}");
        }
    }

    fn finish(&mut self, mut source: Source) -> Vec<Duration> {
        let (took, durations) = source.stop();
        self.slowest_stop = self.slowest_stop.max(took);
        self.deepest = self.deepest.max(source.deepest);
        self.heap_calls += source.progress.heap_calls.load(Ordering::SeqCst);
        source.input.release_fully();
        durations
    }

    fn steady(&mut self, frames: u64, seconds: u64) {
        let mut sources = [0, 1].map(|id| Source::start(id, frames, Pace::Real));
        read(
            &mut sources,
            Duration::from_secs(seconds),
            Duration::from_millis(20),
        );
        let lost: u64 = sources.iter().map(|source| source.dropped).sum();
        let mut durations = sources.map(|source| self.finish(source)).concat();
        durations.sort_unstable();
        let count = durations.len();
        let p999 = durations[(count * 999).div_ceil(1000) - 1];
        let longest = durations[count - 1];
        print!(
            " | {frames} frames: n={count} p50={:?} p99.9={p999:?} max={longest:?}",
            durations[count / 2]
        );
        self.limit("loss while steady", lost == 0);
        if frames == 512 {
            self.limit("push duration", p999 <= P999 && longest <= LONGEST);
        }
    }

    fn slow_reader(&mut self, seconds: u64) {
        let mut sources = [0, 1].map(|id| Source::start(id, 512, Pace::Real));
        read(
            &mut sources,
            Duration::from_secs(seconds),
            Duration::from_secs(1),
        );
        let lost: u64 = sources.iter().map(|source| source.dropped).sum();
        self.limit("loss with a reader that sleeps for 1 s", lost == 0);
        for source in &mut sources {
            source.drain();
        }
        let emptied = [sources[0].next, sources[1].next];
        thread::sleep(Duration::from_secs(12));
        read(
            &mut sources,
            Duration::from_secs(2),
            Duration::from_millis(20),
        );
        for (source, emptied) in sources.into_iter().zip(emptied) {
            // The ring was empty, so exactly the whole batches of ten seconds fit.
            let start = emptied + RING / 512 * 512;
            let exact = source.gaps.len() == 1 && source.gaps[0].start == start;
            let missing = source
                .gaps
                .iter()
                .map(|gap| gap.end - gap.start)
                .sum::<u64>();
            print!(" | gap after the stall: {missing}");
            self.limit("one exact gap after the stall", exact);
            self.limit(
                "length of the gap",
                (RING / 100 * 15..=RING / 100 * 25).contains(&missing),
            );
            self.finish(source);
        }
    }

    fn stops(&mut self, count: u64, random: &mut Random) {
        let (mut full, mut inside) = (0, 0);
        for run in 0..count {
            let fills = run % 2 == 1;
            let mut sources =
                [0, 1].map(|id| Source::start(id, 512, Pace::Fast(random.below(u64::MAX))));
            // A full ring holds 937 batches.
            let target = if fills { 960 } else { 20 } + random.below(200);
            while sources.iter().any(|source| source.done() < target) {
                if !fills {
                    sources.iter_mut().for_each(Source::drain);
                }
            }
            let until = clock::now() + random.below(20_000);
            while clock::now() < until {
                std::hint::spin_loop();
            }
            for mut source in sources {
                let begun = source.progress.begun.load(Ordering::SeqCst);
                inside += u64::from(begun > source.done());
                let (took, _) = source.stop();
                full += u64::from(fills && source.dropped > 0);
                self.slowest_stop = self.slowest_stop.max(took);
                self.heap_calls += source.progress.heap_calls.load(Ordering::SeqCst);
                source.input.release_fully();
            }
        }
        print!(
            " | {count} stops of two sources: {full} with a full ring, {inside} during a callback"
        );
        self.limit("stops with a full ring", full == count);
    }

    /// Releases each input while a callback is inside, and lets callbacks go on afterwards. `spare`
    /// is how many rings other tests may hold at the end.
    fn teardown(&mut self, cycles: u64, spare: usize, random: &mut Random) {
        let mut inside = 0;
        let before = heap::in_use();
        for _ in 0..cycles {
            let source = Source::start(0, 4_096, Pace::Fast(random.below(u64::MAX)));
            while source.done() < 2 {
                std::hint::spin_loop();
            }
            let begun = loop {
                let begun = source.progress.begun.load(Ordering::SeqCst);
                if begun > source.done() {
                    break begun;
                }
            };
            source.gate.close();
            inside += u64::from(!source.input.release());
            while source.done() < begun + 2 {
                thread::yield_now();
            }
            source.progress.finish.store(true, Ordering::SeqCst);
            source.thread.unwrap().join().unwrap();
            source.input.release_fully();
        }
        let grown = heap::in_use().saturating_sub(before);
        print!(
            " | {cycles} teardowns: {inside} released during a callback, {grown} bytes still in use"
        );
        let ring = RING as usize * size_of::<f32>();
        self.limit("live buffers after teardown", grown < ring * (spare + 1));
        self.limit("teardown during a callback", inside > 0);
    }
}

fn read(sources: &mut [Source], time: Duration, pause: Duration) {
    let end = Instant::now() + time;
    while Instant::now() < end {
        thread::sleep(pause);
        sources.iter_mut().for_each(Source::drain);
    }
}

/// Busy and total time of all processors, in ticks.
fn processors() -> (u64, u64) {
    let mut load = [0_u32; 4];
    let mut count = load.len() as u32;
    unsafe extern "C" {
        fn host_statistics(host: u32, flavor: i32, info: *mut u32, count: *mut u32) -> i32;
        fn mach_host_self() -> u32;
    }
    const HOST_CPU_LOAD_INFO: i32 = 3;
    // SAFETY: the pointers are valid for the call, and `count` is the room in `load`.
    let result = unsafe {
        host_statistics(
            mach_host_self(),
            HOST_CPU_LOAD_INFO,
            load.as_mut_ptr(),
            &raw mut count,
        )
    };
    assert_eq!(result, 0);
    let [user, system, idle, nice] = load.map(u64::from);
    (user + system + nice, user + system + nice + idle)
}

fn busy_since(before: (u64, u64)) -> f64 {
    let now = processors();
    100.0 * (now.0 - before.0) as f64 / (now.1 - before.1).max(1) as f64
}

fn busy_now() -> f64 {
    let before = processors();
    thread::sleep(Duration::from_secs(2));
    busy_since(before)
}

/// What this process has used since it started.
fn usage() -> libc::rusage {
    // SAFETY: plain numbers, for which zero is a valid value, filled by the call below.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: the pointer is valid for the call.
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &raw mut usage) };
    usage
}

/// The share of all processors that this process used since it started, times the wall time.
fn own_seconds() -> f64 {
    let usage = usage();
    let seconds = |time: libc::timeval| time.tv_sec as f64 + f64::from(time.tv_usec) / 1e6;
    seconds(usage.ru_utime) + seconds(usage.ru_stime)
}

/// Runs one round and returns whether it held every limit, and whether it counts.
fn round(seed: u64, seconds: u64, stops: u64, teardowns: u64) -> (bool, bool) {
    let before = busy_now();
    let (load, own, wall) = (processors(), own_seconds(), Instant::now());
    let mut round = Round {
        passed: true,
        heap_calls: 0,
        slowest_stop: Duration::ZERO,
        deepest: 0,
    };
    let mut random = Random(seed);
    print!("round seed={seed}");
    round.steady(512, seconds);
    round.steady(128, seconds);
    round.slow_reader(seconds);
    round.stops(stops, &mut random);
    round.teardown(teardowns, 0, &mut random);
    let (heap_calls, stop) = (round.heap_calls, round.slowest_stop);
    print!(
        " | heap calls={heap_calls} slowest stop={stop:?} deepest queue={}",
        round.deepest
    );
    round.limit("heap calls", heap_calls == 0);
    round.limit("stop time", stop <= STOP);
    let cores = thread::available_parallelism().map_or(1, usize::from) as f64;
    let mine = 100.0 * (own_seconds() - own) / (wall.elapsed().as_secs_f64() * cores);
    let others = busy_since(load) - mine;
    let after = busy_now();
    let counts = before <= BUSY && after <= BUSY && others <= BUSY;
    println!(
        " | busy before={before:.1}% others={others:.1}% after={after:.1}% | counts={counts} | passed={}",
        round.passed
    );
    (round.passed, counts)
}

/// A short round with the same checks and no claim about time.
#[test]
fn the_checks_hold_in_a_short_round() {
    let mut round = Round {
        passed: true,
        heap_calls: 0,
        slowest_stop: Duration::ZERO,
        deepest: 0,
    };
    let mut random = Random(1);
    round.stops(20, &mut random);
    round.teardown(100, 20, &mut random);
    println!();
    assert!(round.passed);
    assert_eq!(round.heap_calls, 0);
}

/// Otherwise the callback waits for the kernel to supply each page of the ring, for the first ten
/// seconds. An optimized build turns memory that starts as zeros into pages that do not exist yet,
/// so only such a build can fail this, and a debug build leaves it out. Not `#[ignore]`, because a
/// complete check accepts no ignored test. A pass counts only from a run of this test on its own, as
/// in the CI: among other tests a ring may get memory that they used and released, with its pages.
#[cfg(not(debug_assertions))]
#[test]
fn the_ring_is_in_memory_before_the_first_callback() {
    // Kept, because released memory may come back with its pages.
    let mut ports = Vec::new();
    // So small that a full ring uses all records and all samples.
    let mut samples = [0.5; 64];
    // Other tests add page faults of their own, but not at the same place in every ring. So the
    // lowest count of all rings tells, for each 64 batches, whose samples are one page of 16 KB.
    let mut lowest = [i64::MAX; RING as usize / 64 / 64];
    for _ in 0..8 {
        let (producer, consumer, gate) = audio_port(RATE).unwrap();
        gate.open();
        let input = Registration::new(producer, RATE).expect("a free slot");
        for (lowest, page) in lowest.iter_mut().zip(0..) {
            let before = page_faults();
            for batch in page * 64..(page + 1) * 64 {
                deliver(input.client(), &mut samples, batch * 64, 0);
            }
            *lowest = (page_faults() - before).min(*lowest);
        }
        assert_eq!(gate.close().accepted, lowest.len() as u64 * 64 * 64);
        input.release_fully();
        ports.push(consumer);
    }
    let faults: i64 = lowest.iter().sum();
    // Without memory of their own the samples take 117 pages, and the records about 22.
    assert!(faults < 10, "{faults} page faults");
}

#[cfg(not(debug_assertions))]
fn page_faults() -> i64 {
    let usage = usage();
    usage.ru_minflt + usage.ru_majflt
}

/// Behind a feature and not `#[ignore]`, because a complete check accepts no ignored test.
#[cfg(feature = "measurement")]
#[test]
fn acceptance() {
    // Another one each time. The output names it, so that a round can be repeated.
    let seed =
        std::env::var("TURNLILT_SEED").map_or_else(|_| clock::now(), |seed| seed.parse().unwrap());
    let (passed, counts) = round(seed, 30, 200, 1_000);
    assert!(counts, "the round does not count, because the Mac was busy");
    assert!(passed);
}
