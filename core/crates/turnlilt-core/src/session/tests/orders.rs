//! Generated event orders. The same seed always gives the same order, on every system.
//!
//! `TURNLILT_SEED=n` replays one seed and `TURNLILT_SEEDS=a..b` runs others. A failure prints the
//! seed and the shortest list of steps that still fails. Keep that list as a test in `tests.rs`,
//! because a seed changes its meaning with the generator.

use std::collections::BTreeMap;
use std::env;
use std::ops::Range;
use std::thread;

use super::host::{Device, Timer, Words};
use super::properties::{LIVENESS, SAFETY, Violation};
use super::reachability::SITUATIONS;
use super::world::{Devices, Ending, Step, Store, World};
use crate::session::*;

const SEEDS: Range<u64> = 0..10_000;
const STEPS: usize = 60;
const SESSIONS: usize = 4;
const ENDINGS: [Ending; 7] = [
    stopped(Devices::Prompt),
    stopped(Devices::Late),
    stopped(Devices::Silent),
    quits(Devices::Prompt, Store::Works),
    quits(Devices::Silent, Store::Works),
    quits(Devices::Prompt, Store::Stuck),
    quits(Devices::Silent, Store::Stuck),
];

const fn stopped(devices: Devices) -> Ending {
    Ending {
        devices,
        store: Store::Works,
        stops_first: true,
    }
}

/// Quit in the middle of whatever happens.
const fn quits(devices: Devices, store: Store) -> Ending {
    Ending {
        devices,
        store,
        stops_first: false,
    }
}

/// SplitMix64.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    fn pick<T: Copy>(&mut self, choices: &[(usize, T)]) -> T {
        let mut at = self.below(choices.iter().map(|(weight, _)| weight).sum());
        for (weight, choice) in choices {
            if at < *weight {
                return *choice;
            }
            at -= weight;
        }
        choices[0].1
    }
}

/// The steps that would do something now, with their weights.
fn possible(world: &World, random: &mut Random) -> Vec<(usize, Step)> {
    let state = world.state();
    let host = &world.host;
    let inputs = random.pick(&[
        (3, Inputs::Both),
        (1, Inputs::Microphone),
        (1, Inputs::SystemAudio),
    ]);
    let kind = random.pick(&[(1, SwitchKind::Meeting), (1, SwitchKind::Folder)]);
    let mut steps = vec![
        (2, Step::Stop),
        (1, Step::Sleep),
        (1, Step::Acknowledge),
        (1, Step::AcknowledgeOlder),
        (1, Step::KeepRecordingLate),
        (1, Step::UnknownOperation),
        (2, Step::Repeat(random.below(12))),
    ];
    if random.below(8) == 0 {
        steps.push((1, Step::Quit));
    }
    if world.history.sessions.len() < SESSIONS {
        let weight = if state.can_start { 30 } else { 1 };
        steps.push((weight, Step::Start(inputs)));
        steps.push((weight / 2 + 1, Step::Resume(inputs)));
        steps.push((1, Step::ResumeMissingNote));
        steps.push((1, Step::SwitchFromOlder));
        let ready = state.phase == Phase::Recording && state.switch.is_none();
        steps.push((if ready { 12 } else { 1 }, Step::Switch(kind, inputs)));
    }
    if state.switch.is_some() {
        steps.push((2, Step::KeepRecording));
    }
    if !host.input_checks.is_empty() {
        steps.push((30, Step::InputsChecked(true)));
        steps.push((2, Step::InputsChecked(false)));
        for access in [Access::Needed, Access::Works, Access::Unknown] {
            steps.push((2, Step::Access(Source::SystemAudio, access)));
        }
    }
    if !host.destination_checks.is_empty() {
        steps.push((20, Step::DestinationChecked(true)));
        steps.push((4, Step::DestinationChecked(false)));
    }
    for source in Source::ALL {
        let has = |wanted: fn(Device) -> bool| host.device(source, wanted).is_some();
        if has(|device| matches!(device, Device::Opening(_))) {
            steps.push((14, Step::Opens(source, true)));
            steps.push((3, Step::Opens(source, false)));
        }
        if has(|device| matches!(device, Device::Closing(_))) {
            steps.push((14, Step::Closes(source)));
        }
        if has(|device| device == Device::Open) {
            steps.push((2, Step::Ends(source)));
            steps.push((2, Step::Silent(source, true)));
            steps.push((1, Step::Silent(source, false)));
            steps.push((2, Step::Away(source, true)));
            steps.push((2, Step::Away(source, false)));
        }
        if has(|device| matches!(device, Device::Open | Device::Closing(_))) {
            steps.push((6, Step::Frame(source)));
        }
        let replies = host.device_replies.get(&source);
        if replies.is_some_and(|replies| !replies.is_empty()) {
            steps.push((20, Step::DeviceReplies(source)));
        }
        if !world.history.sessions.is_empty() {
            steps.push((1, Step::WrongGeneration(source)));
        }
    }
    steps.push((8, Step::CommitBegins(inputs)));
    if host.commit_runs() {
        steps.push((14, Step::CommitEnds(true)));
        steps.push((2, Step::CommitEnds(false)));
    }
    if host.has_job() {
        steps.push((25, Step::StoreRuns(true)));
        steps.push((1, Step::StoreRuns(false)));
    }
    if !host.store_replies.is_empty() {
        steps.push((25, Step::StoreReplies));
    }
    if !host.speech.is_empty() {
        steps.push((10, Step::SpeechEnds(Words::All)));
        steps.push((3, Step::SpeechEnds(Words::Part)));
        steps.push((3, Step::SpeechEnds(Words::None)));
    }
    if !host.timers.is_empty() {
        steps.push((1, Step::OldestDeadline));
        for (weight, timer) in [
            (1, Timer::Setup),
            (3, Timer::Open(Source::Microphone)),
            (3, Timer::Open(Source::SystemAudio)),
            (3, Timer::Close(Source::Microphone)),
            (3, Timer::Close(Source::SystemAudio)),
            (3, Timer::Drain),
            (3, Timer::Speech),
            (1, Timer::Switch),
        ] {
            if host.timers.iter().any(|(_, pending)| *pending == timer) {
                steps.push((weight, Step::Deadline(timer)));
            }
        }
    }
    steps
}

/// A failed order: how everything ended, or `None` if a step itself broke the property.
struct Failure {
    steps: Vec<Step>,
    ending: Option<Ending>,
    violation: Violation,
}

/// Replays the steps, then lets everything end in each way that is asked for.
fn failure(only: Option<&'static str>, steps: &[Step], endings: &[Ending]) -> Option<Failure> {
    let world = World::run(only, steps);
    let failed = |ending, violation| Failure {
        steps: steps.to_vec(),
        ending,
        violation,
    };
    if let Some(violation) = world.violation {
        return Some(failed(None, violation));
    }
    endings.iter().find_map(|ending| {
        let mut world = world.clone();
        world.settle(*ending);
        let violation = world.violation?;
        Some(failed(Some(*ending), violation))
    })
}

/// Runs one seed and counts the situations that its steps reached.
fn run(
    seed: u64,
    only: Option<&'static str>,
    reached: &mut BTreeMap<&'static str, u64>,
) -> Option<Failure> {
    let mut random = Random(seed);
    let mut world = World::new(only);
    let mut steps = Vec::with_capacity(STEPS);
    while steps.len() < STEPS && world.violation.is_none() {
        let choices = possible(&world, &mut random);
        let step = random.pick(&choices);
        if world.step(step) {
            steps.push(step);
        }
    }
    if let Some(violation) = world.violation {
        return Some(Failure {
            steps,
            ending: None,
            violation,
        });
    }
    for ending in ENDINGS {
        let mut end = world.clone();
        end.settle(ending);
        if let Some(violation) = end.violation {
            return Some(Failure {
                steps,
                ending: Some(ending),
                violation,
            });
        }
    }
    for (name, count) in world.reached {
        *reached.entry(name).or_default() += count;
    }
    None
}

/// Deletes steps, in halves and then one by one, while the same property still fails.
fn shrink(only: Option<&'static str>, mut worst: Failure) -> Failure {
    let property = worst.violation.property;
    let mut size = worst.steps.len().div_ceil(2);
    loop {
        let mut shorter = false;
        let mut at = 0;
        while at < worst.steps.len() {
            let mut steps = worst.steps.clone();
            steps.drain(at..(at + size).min(steps.len()));
            match failure(only, &steps, &ENDINGS) {
                Some(found) if found.violation.property == property => {
                    worst = found;
                    shorter = true;
                }
                _ => at += size,
            }
        }
        if size == 1 && !shorter {
            return worst;
        }
        size = size.div_ceil(2);
    }
}

fn report(seed: u64, failure: &Failure) -> String {
    format!(
        "violated {} with TURNLILT_SEED={seed}\nshortest steps: {:?}\nending: {:?}\n{}",
        failure.violation.property, failure.steps, failure.ending, failure.violation.detail
    )
}

fn number(text: &str) -> u64 {
    text.parse().expect("a seed is a number")
}

#[test]
fn generated_orders_keep_every_property() {
    let seeds = match (env::var("TURNLILT_SEED"), env::var("TURNLILT_SEEDS")) {
        (Ok(seed), _) => number(&seed)..number(&seed) + 1,
        (_, Ok(seeds)) => {
            let (first, end) = seeds.split_once("..").expect("a range such as 0..100");
            number(first)..number(end)
        }
        _ => SEEDS,
    };
    let only = env::var("TURNLILT_PROPERTY").ok().map(|wanted| {
        let mut known = SAFETY
            .iter()
            .map(|(name, _)| *name)
            .chain(LIVENESS.iter().copied());
        let found = known.find(|name| *name == wanted);
        found.unwrap_or_else(|| panic!("no property is called {wanted}"))
    });

    let workers = thread::available_parallelism()
        .map_or(1, |n| n.get() as u64)
        .min(8);
    let mut reached = BTreeMap::new();
    let mut failed: Option<(u64, Failure)> = None;
    thread::scope(|scope| {
        let workers: Vec<_> = (0..workers)
            .map(|worker| {
                let seeds = seeds
                    .clone()
                    .skip(worker as usize)
                    .step_by(workers as usize);
                scope.spawn(move || {
                    let mut reached = BTreeMap::new();
                    for seed in seeds {
                        if let Some(failure) = run(seed, only, &mut reached) {
                            return (reached, Some((seed, failure)));
                        }
                    }
                    (reached, None)
                })
            })
            .collect();
        for worker in workers {
            let (counts, failure) = worker.join().expect("a worker finished");
            for (name, count) in counts {
                *reached.entry(name).or_insert(0) += count;
            }
            // The lowest seed, whatever the number of workers.
            if let Some(found) = failure
                && failed.as_ref().is_none_or(|(seed, _)| found.0 < *seed)
            {
                failed = Some(found);
            }
        }
    });
    if let Some((seed, failure)) = failed {
        panic!("{}", report(seed, &shrink(only, failure)));
    }
    if seeds == SEEDS && only.is_none() {
        for name in SITUATIONS {
            println!("{name}: {}", reached.get(name).unwrap_or(&0));
        }
        let missing: Vec<_> = SITUATIONS
            .iter()
            .filter(|name| !reached.contains_key(*name))
            .collect();
        assert!(missing.is_empty(), "never reached: {missing:?}");
    }
}
