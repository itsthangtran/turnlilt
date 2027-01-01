mod faults;
mod library;
mod words;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rusqlite::Connection;
use tempfile::TempDir;

use super::recorder::{MAX_SECONDS_WAITING_FOR_STORE, Work};
use super::{KeptAudio, Platform, Recovered, State};
use crate::audio::{
    CaptureInput, EndCause, InputAccess, InputEvent, InputProblem, Producer, Push, Report,
    audio_port,
};
use crate::media::MEDIA_DIR;
use crate::session::{
    Blocker, CLOSE_DEADLINE, DRAIN_DEADLINE, Destination, Generation, InputState, Inputs,
    MeetingSetup, OPEN_DEADLINE, OutcomeKind, Phase, Problem, Source, SwitchKind,
};
use crate::speech::Speech;
use crate::{Core, DATABASE_FILE, KeepAudio, PanelEvent, Presentation, lock};

const RATE: u64 = 48_000;
const BATCH: u64 = 512;
const HEADER: usize = 68;
const OVERLOADS: u32 = 3;
const MS: Duration = Duration::from_millis(1);
const SECOND: Duration = Duration::from_secs(1);
const HOUR: Duration = Duration::from_secs(60 * 60);
const PATIENCE: Duration = Duration::from_secs(30);
const PROFILE: &str = "TURNLILT_TEST_PROFILE";
const PASSES_FOR_A_FRESH_CLOCK_AND_ITS_EFFECTS: u32 = 3;
const BOTH: [Source; 2] = Source::ALL;
const NAMES: [&str; 2] = ["mic", "system"];

#[track_caller]
fn poll<T>(mut look: impl FnMut() -> Option<T>, never: impl FnOnce() -> String) -> T {
    let limit = Instant::now() + PATIENCE;
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(Instant::now() < limit, "{}", never());
        #[expect(clippy::disallowed_methods, reason = "spaces the looks of a poll")]
        thread::sleep(MS);
    }
}

#[derive(Clone, Copy)]
struct Script {
    check: Option<Result<InputAccess, InputProblem>>,
    opens: Option<Result<(), InputProblem>>,
    closes: bool,
}

const WORKS: Script = Script {
    check: Some(Ok(InputAccess::Works)),
    opens: Some(Ok(())),
    closes: true,
};

struct Device {
    report: Report,
    producer: Producer,
    next: u64,
    accepted: Vec<u64>,
    closed: bool,
}

#[derive(Default)]
struct Room {
    scripts: BTreeMap<Source, Script>,
    devices: BTreeMap<Source, Vec<Arc<Mutex<Device>>>>,
    unanswered: Vec<Report>,
}

type Look = Box<dyn FnMut(&Sim) + Send>;

struct Sim {
    now: AtomicU64,
    on_session_look: Mutex<Option<Look>>,
    room: Mutex<Room>,
    inputs: AtomicUsize,
    checks: AtomicUsize,
    tested: AtomicBool,
    speech: Option<Arc<words::Engine>>,
    breaks: Mutex<Option<&'static str>>,
}

struct SimPlatform(Arc<Sim>);

struct SimInput {
    sim: Arc<Sim>,
    source: Source,
    report: Option<Report>,
    device: Option<Arc<Mutex<Device>>>,
}

impl Platform for SimPlatform {
    fn input(&self, source: Source, report: Report) -> Box<dyn CaptureInput> {
        self.0.may_break();
        self.0.inputs.fetch_add(1, Ordering::SeqCst);
        Box::new(SimInput {
            sim: Arc::clone(&self.0),
            source,
            report: Some(report),
            device: None,
        })
    }

    fn now(&self) -> u64 {
        if thread::current().name() == Some("turnlilt-session")
            && let Some(look) = &mut *lock(&self.0.on_session_look)
        {
            look(&self.0);
        }
        self.0.now()
    }

    fn speech(&self) -> Option<Arc<dyn Speech>> {
        let engine = self.0.speech.clone()?;
        Some(engine)
    }

    fn wall(&self) -> SystemTime {
        self.0.may_break();
        UNIX_EPOCH + Duration::from_secs(1_700_000_000) + Duration::from_nanos(self.now())
    }
}

impl Sim {
    fn now(&self) -> u64 {
        self.now.load(Ordering::SeqCst)
    }

    fn advance(&self, time: Duration) {
        let ns = u64::try_from(time.as_nanos()).unwrap();
        self.now.fetch_add(ns, Ordering::SeqCst);
    }

    fn may_break(&self) {
        let name = *lock(&self.breaks);
        assert!(
            name.is_none() || thread::current().name() != name,
            "as asked"
        );
    }

    fn script(&self, source: Source) -> Script {
        let room = lock(&self.room);
        room.scripts.get(&source).copied().unwrap_or(WORKS)
    }
}

impl CaptureInput for SimInput {
    fn check(&mut self) {
        self.sim.checks.fetch_add(1, Ordering::SeqCst);
        let room = lock(&self.sim.room);
        let records = room.devices.values().flatten().any(|d| !lock(d).closed);
        drop(room);
        self.sim.tested.fetch_or(records, Ordering::SeqCst);
        self.look();
    }

    fn look(&mut self) {
        let Some(result) = self.sim.script(self.source).check else {
            let report = Arc::new(Mutex::new(self.report.take().expect("checked once")));
            let later = Arc::clone(&report);
            self.report = Some(Box::new(move |event| (*lock(&report))(event)));
            let later = Box::new(move |event| (*lock(&later))(event));
            return lock(&self.sim.room).unanswered.push(later);
        };
        if let Some(report) = &mut self.report {
            report(InputEvent::Checked(result));
        }
    }

    fn open(&mut self) {
        let mut report = self.report.take().expect("opened once");
        match self.sim.script(self.source).opens {
            Some(Ok(())) => {
                let (producer, consumer, gate) = audio_port(48_000).unwrap();
                let device = Arc::new(Mutex::new(Device {
                    report: Box::new(|_| {}),
                    producer,
                    next: 0,
                    accepted: Vec::new(),
                    closed: false,
                }));
                self.device = Some(Arc::clone(&device));
                let mut room = lock(&self.sim.room);
                let devices = room.devices.entry(self.source).or_default();
                devices.push(Arc::clone(&device));
                report(InputEvent::Opened {
                    rate: 48_000,
                    consumer,
                    gate,
                });
                lock(&device).report = report;
            }
            Some(Err(problem)) => report(InputEvent::NotOpened(problem)),
            None => {}
        }
    }

    fn close(&mut self) {
        if self.sim.script(self.source).closes
            && let Some(device) = &self.device
        {
            let mut device = lock(device);
            device.closed = true;
            (device.report)(InputEvent::Closed {
                overloads: OVERLOADS,
            });
        }
    }
}

impl Drop for SimInput {
    fn drop(&mut self) {
        let device = self.device.as_ref();
        if device.is_some_and(|device| !lock(device).closed) {
            self.close();
        }
        self.sim.inputs.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Device {
    fn play(&mut self, now: u64, frames: u64) {
        let mut left = frames;
        while left > 0 {
            self.batch(left.min(BATCH), now - left * 1_000_000_000 / RATE);
            left -= left.min(BATCH);
        }
    }

    fn batch(&mut self, frames: u64, host_time: u64) -> Push {
        let first = self.next;
        self.next += frames;
        let samples: Vec<_> = (first..self.next).map(sample).collect();
        let push = self.producer.push(samples, first, host_time);
        if push == Push::Accepted {
            self.accepted.extend(first..self.next);
        }
        push
    }
}

fn value(frame: u64) -> i16 {
    i16::try_from(frame % 30_000).unwrap() + 1
}

fn sample(frame: u64) -> f32 {
    f32::from(value(frame)) / f32::from(i16::MAX)
}

struct Rig {
    core: Core,
    sim: Arc<Sim>,
}

impl Rig {
    fn open(profile: &TempDir) -> Self {
        Self::open_at(profile.path())
    }

    fn open_at(profile: &Path) -> Self {
        Self::open_with(profile, Some(Arc::default()))
    }

    fn open_with(profile: &Path, speech: Option<Arc<words::Engine>>) -> Self {
        Self::open_later(profile, speech, Duration::ZERO)
    }

    fn open_later(profile: &Path, speech: Option<Arc<words::Engine>>, later: Duration) -> Self {
        let sim = Arc::new(Sim {
            now: AtomicU64::new(1_000_000_000 + u64::try_from(later.as_nanos()).unwrap()),
            on_session_look: Mutex::default(),
            room: Mutex::default(),
            inputs: AtomicUsize::new(0),
            checks: AtomicUsize::new(0),
            tested: AtomicBool::new(false),
            speech,
            breaks: Mutex::default(),
        });
        let platform = Arc::new(SimPlatform(Arc::clone(&sim)));
        let core = Core::open_with(profile, platform).unwrap();
        Self { core, sim }
    }

    fn keep_audio(&self) {
        let kept = KeepAudio::Days7;
        self.core.set_keep_audio(kept).unwrap();
    }

    fn script(&self, source: Source, script: Script) {
        lock(&self.sim.room).scripts.insert(source, script);
    }

    #[track_caller]
    fn until(&self, what: &str, reached: impl Fn(&State) -> bool) -> Arc<State> {
        self.until_after(|| {}, what, reached)
    }

    #[track_caller]
    fn until_after(
        &self,
        step: impl Fn(),
        what: &str,
        reached: impl Fn(&State) -> bool,
    ) -> Arc<State> {
        poll(
            || {
                step();
                Some(self.core.state()).filter(|state| reached(state))
            },
            || format!("never {what}: {:?}", self.core.state()),
        )
    }

    #[track_caller]
    fn wait(&self, what: &str, reached: impl Fn() -> bool) {
        self.until(what, |_| reached());
    }

    #[track_caller]
    fn after(&self, time: Duration, what: &str, reached: impl Fn(&State) -> bool) -> Arc<State> {
        self.until_after(|| self.advance(time), what, reached)
    }

    #[track_caller]
    fn record(&self, inputs: Inputs) -> Arc<State> {
        self.core.start_meeting(setup("Weekly Sync", inputs));
        self.until("recording", |s| s.meeting.phase == Phase::Recording)
    }

    #[track_caller]
    fn settled(&self) {
        self.settle(true);
    }

    #[track_caller]
    fn session_settled(&self) {
        self.settle(false);
    }

    #[track_caller]
    fn settle(&self, after_store: bool) {
        let limit = Instant::now() + PATIENCE;
        let mut passes = 0;
        loop {
            let (reply, answered) = mpsc::channel();
            let work = &self.core.shared().work;
            let ask = Work::Settled { reply, after_store };
            work.send(ask).unwrap();
            let quiet = answered.recv_timeout(PATIENCE).expect("never answered");
            passes += 1;
            if quiet && passes >= PASSES_FOR_A_FRESH_CLOCK_AND_ITS_EFFECTS {
                return;
            }
            assert!(Instant::now() < limit, "never settled");
        }
    }

    #[must_use = "dropping it lets the session thread go on"]
    #[track_caller]
    fn hold_session_after_a_pass(&self) -> mpsc::Receiver<()> {
        let (stands, held) = mpsc::sync_channel(0);
        self.core.shared().work.send(Work::Hold(stands)).unwrap();
        held.recv_timeout(PATIENCE).expect("never held");
        held
    }

    #[must_use = "dropping it lets the session thread go on"]
    fn hold_session_at_look(
        &self,
        last: u32,
        mut at_each: impl FnMut(&Sim, u32) + Send + 'static,
    ) -> mpsc::Receiver<()> {
        let (stands, held) = mpsc::sync_channel(0);
        let mut look = 0;
        *lock(&self.sim.on_session_look) = Some(Box::new(move |sim| {
            look += 1;
            if look <= last {
                at_each(sim, look);
            }
            if look == last {
                let _ = stands.send(()).and_then(|()| stands.send(()));
            }
        }));
        held
    }

    fn advance(&self, time: Duration) {
        self.sim.advance(time);
        self.core.woke();
    }

    fn device(&self, source: Source) -> Arc<Mutex<Device>> {
        let room = lock(&self.sim.room);
        Arc::clone(room.devices[&source].last().unwrap())
    }

    fn opened(&self) -> usize {
        lock(&self.sim.room).devices.values().map(Vec::len).sum()
    }

    #[track_caller]
    fn released(&self) {
        self.wait("released", || self.sim.inputs.load(Ordering::SeqCst) == 0);
    }

    fn play(&self, sources: &[Source], time: Duration) {
        for _ in 0..time.as_millis() / 100 {
            self.advance(100 * MS);
            for source in sources {
                lock(&self.device(*source)).play(self.sim.now(), RATE / 10);
            }
            self.session_settled();
        }
    }

    #[track_caller]
    fn commit(&self, sources: &[Source]) {
        for source in sources {
            let accepted = lock(&self.device(*source)).accepted.len() as u64;
            self.after(SECOND, "committed", |_| {
                lock(&self.core.store).committed((*source).into()) == accepted
            });
        }
    }

    #[track_caller]
    fn finished(&self) -> (OutcomeKind, Duration) {
        let state = self.until("finished", |s| {
            s.meeting.phase == Phase::Idle && s.meeting.outcome.is_some()
        });
        let outcome = state.meeting.outcome.as_ref().unwrap();
        (outcome.kind, outcome.length)
    }

    #[track_caller]
    fn stop(&self) -> (OutcomeKind, Duration) {
        self.core.stop_meeting();
        self.finished()
    }
}

fn setup(title: &str, inputs: Inputs) -> MeetingSetup {
    MeetingSetup {
        title: title.into(),
        inputs,
    }
}

fn stored<T: rusqlite::types::FromSql>(profile: &TempDir, query: &str) -> Vec<T> {
    let conn = Connection::open(profile.path().join(DATABASE_FILE)).unwrap();
    let mut statement = conn.prepare(query).unwrap();
    let rows = statement.query_map([], |row| row.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

fn kept(profile: &TempDir, source: &str) -> Vec<i16> {
    let query = format!("SELECT file FROM media WHERE source = '{source}'");
    let file: String = stored(profile, &query).pop().unwrap();
    let bytes = fs::read(profile.path().join(MEDIA_DIR).join(file)).unwrap();
    let frames = bytes[HEADER..].as_chunks::<2>().0;
    frames.iter().map(|b| i16::from_le_bytes(*b)).collect()
}

fn values(frames: &[u64]) -> Vec<i16> {
    frames.iter().map(|frame| value(*frame)).collect()
}

#[track_caller]
fn assert_close(time: Duration, expected: Duration) {
    assert!(time.abs_diff(expected) < MS, "{time:?}, not {expected:?}");
}

#[test]
fn two_sources_record_stop_and_save_every_accepted_frame() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    let state = rig.record(Inputs::Both);
    assert!(state.meeting.indicator);
    assert!(!format!("{state:?}").contains("Weekly Sync"));
    assert_eq!(state.panel.presentation, Presentation::Visible);

    rig.play(&BOTH, 3 * SECOND);
    rig.wait("a level", || {
        rig.core.microphone_level().is_some_and(|l| l > 0.5)
    });
    rig.core.set_keep_audio(KeepAudio::Off).unwrap();
    let (kind, length) = rig.stop();
    assert_eq!(kind, OutcomeKind::Saved);
    assert_close(length, 3 * SECOND);
    let state = rig.core.state();
    assert!(!state.meeting.indicator && state.meeting.can_start);
    assert_eq!(rig.core.microphone_level(), None);
    rig.released();

    let devices = BOTH.map(|source| rig.device(source));
    for device in &devices {
        let mut device = lock(device);
        assert!(device.closed);
        assert_eq!(device.batch(BATCH, rig.sim.now()), Push::Refused);
    }
    drop(rig);
    for (device, source) in devices.iter().zip(NAMES) {
        let accepted = &lock(device).accepted;
        assert_eq!(accepted.len() as u64, 3 * RATE);
        assert_eq!(kept(&profile, source), values(accepted));
    }
    let sessions: Vec<String> = stored(&profile, "SELECT state || end_reason FROM sessions");
    assert_eq!(sessions, ["savedstopped"]);
    assert_eq!(stored::<i64>(&profile, "SELECT count(*) FROM gaps"), [0]);
}

#[test]
fn nothing_is_kept_unless_the_user_asked_before_the_start() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.record(Inputs::Both);
    rig.keep_audio();
    rig.play(&BOTH, 2 * SECOND);
    assert_eq!(rig.stop().0, OutcomeKind::Saved);
    drop(rig);
    assert!(!profile.path().join(MEDIA_DIR).exists());
    let committed: Vec<i64> = stored(&profile, "SELECT committed FROM session_inputs");
    assert_eq!(committed, [96_000; 2]);
}

#[test]
fn a_slow_disk_leaves_one_timed_gap_and_no_other_loss() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    rig.record(Inputs::Both);
    rig.play(&BOTH, SECOND);
    let stuck = lock(&rig.core.store);
    rig.play(&BOTH, 20 * SECOND);
    drop(stuck);
    let devices = BOTH.map(|source| rig.device(source));
    rig.settled();
    rig.play(&BOTH, SECOND);
    assert_eq!(rig.stop().0, OutcomeKind::Saved, "all accepted frames are");
    drop(rig);
    for (device, source) in devices.iter().zip(NAMES) {
        let device = lock(device);
        let lost = device.next - device.accepted.len() as u64;
        assert!(lost > 5 * RATE, "{lost}");
        assert_eq!(kept(&profile, source), values(&device.accepted));
        let gaps: Vec<i64> = stored(
            &profile,
            &format!(
                "SELECT end_ns - start_ns FROM gaps
                 WHERE source = '{source}' AND reason = 'overflow'"
            ),
        );
        let [gap] = gaps[..] else { panic!("{gaps:?}") };
        let missing = Duration::from_nanos(lost * 1_000_000_000 / RATE);
        assert_close(Duration::from_nanos(gap.cast_unsigned()), missing);
        let off: Vec<i64> = stored(
            &profile,
            &format!(
                "SELECT max(abs(session_ns - frame * 1000000000 / {RATE} - (
                     SELECT coalesce(sum(end_ns - start_ns), 0) FROM gaps
                     WHERE gaps.source = mark.source AND end_ns <= mark.session_ns)))
                 FROM clock_marks AS mark
                 WHERE source = '{source}' AND session_ns NOT IN (SELECT start_ns FROM gaps)"
            ),
        );
        assert!(off[0] < 1_000_000, "{off:?}");
    }
}

#[test]
fn settled_waits_for_every_commit_that_follows_a_held_disk() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    rig.record(Inputs::Both);
    rig.play(&BOTH, SECOND);
    let stuck = lock(&rig.core.store);
    rig.play(&BOTH, 20 * SECOND);
    drop(stuck);
    rig.settled();
    let may_wait = MAX_SECONDS_WAITING_FOR_STORE as u64 * RATE;
    for source in BOTH {
        let accepted = lock(&rig.device(source)).accepted.len() as u64;
        let committed = lock(&rig.core.store).committed(source.into());
        assert!(committed + may_wait > accepted, "{committed} of {accepted}");
    }
}

#[test]
fn stop_at_any_moment_saves_exactly_what_was_accepted() {
    for round in 0..40_u64 {
        let profile = TempDir::new().unwrap();
        let rig = Rig::open(&profile);
        rig.keep_audio();
        rig.record(Inputs::Both);
        let devices = BOTH.map(|source| rig.device(source));
        let ended = AtomicBool::new(false);
        let (began, playing) = mpsc::channel();
        thread::scope(|scope| {
            for device in &devices {
                let (sim, ended, began) = (&rig.sim, &ended, began.clone());
                scope.spawn(move || {
                    began.send(()).unwrap();
                    let limit = Instant::now() + 2 * PATIENCE;
                    while !ended.load(Ordering::SeqCst) && Instant::now() < limit {
                        lock(device).batch(BATCH, sim.now());
                        #[expect(
                            clippy::disallowed_methods,
                            reason = "paces the device that plays"
                        )]
                        thread::sleep(Duration::from_micros(200));
                    }
                });
            }
            for _ in &devices {
                playing.recv().unwrap();
            }
            for _ in 0..round % 5 {
                rig.advance(SECOND);
                #[expect(clippy::disallowed_methods, reason = "varies the moment of the stop")]
                thread::sleep(Duration::from_micros(round * 173 % 3_000));
            }
            #[expect(clippy::disallowed_methods, reason = "varies the moment of the stop")]
            thread::sleep(Duration::from_micros(round * 311 % 5_000));
            rig.core.stop_meeting();
            let accepted = || devices.each_ref().map(|d| lock(d).accepted.len());
            let at_stop = accepted();
            let (kind, _) = rig.finished();
            assert_eq!(kind, OutcomeKind::Saved, "round {round}");
            assert_eq!(accepted(), at_stop, "round {round}");
            ended.store(true, Ordering::SeqCst);
        });
        drop(rig);
        for (device, source) in devices.iter().zip(NAMES) {
            let accepted = values(&lock(device).accepted);
            let query = format!("SELECT cutoff FROM session_inputs WHERE source = '{source}'");
            let cutoff: Vec<i64> = stored(&profile, &query);
            assert_eq!(cutoff[0].cast_unsigned(), accepted.len() as u64);
            if !accepted.is_empty() {
                assert_eq!(kept(&profile, source), accepted, "round {round}");
            }
        }
    }
}

#[test]
fn a_stuck_disk_cannot_hold_the_inputs_or_claim_a_complete_save() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    rig.record(Inputs::Both);
    rig.play(&BOTH, SECOND);
    rig.commit(&BOTH);
    let stuck = lock(&rig.core.store);
    rig.play(&BOTH, 2 * SECOND);
    rig.core.stop_meeting();
    let state = rig.until("closed", |s| !s.meeting.indicator);
    assert_eq!(state.meeting.phase, Phase::Stopping);
    assert_eq!(state.meeting.outcome, None);
    rig.after(DRAIN_DEADLINE, "given up", |_| {
        rig.core.shared().commits_ended.load(Ordering::SeqCst) == 1
    });
    drop(stuck);
    let (kind, length) = rig.finished();
    assert_eq!(kind, OutcomeKind::Incomplete);
    assert_close(length, SECOND);
    drop(rig);
    let sessions: Vec<String> = stored(&profile, "SELECT state FROM sessions");
    assert_eq!(sessions, ["recoverable"]);
    assert_eq!(kept(&profile, "mic").len() as u64, RATE);
}

#[test]
fn quit_with_a_stuck_disk_lets_the_app_exit_and_the_next_launch_recovers() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    rig.record(Inputs::Both);
    rig.play(&BOTH, SECOND);
    rig.commit(&BOTH);
    let store = Arc::clone(&rig.core.store);
    let stuck = lock(&store);
    rig.play(&BOTH, SECOND);
    rig.core.quit();
    let state = rig.until("closed", |s| !s.meeting.indicator);
    assert!(!state.may_exit, "the drain has its time");
    let state = rig.after(DRAIN_DEADLINE, "may exit", |s| s.may_exit);
    assert_eq!(state.meeting.phase, Phase::Stopping, "nothing is saved yet");
    drop(rig);

    stuck.fail_writes(true);
    drop(stuck);
    poll(
        || (Arc::strong_count(&store) == 1).then_some(()),
        || "the store thread never ended".into(),
    );
    drop(store);

    let state = Rig::open(&profile).core.state();
    let [Recovered { kind, length }] = state.recovered[..] else {
        panic!("{state:?}");
    };
    assert_eq!(kind, OutcomeKind::Incomplete);
    assert_close(length, SECOND);
    assert_eq!(state.meeting.phase, Phase::Idle);
}

#[test]
fn a_core_that_is_dropped_without_quit_does_not_wait_for_a_stuck_disk() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    let store = Arc::clone(&rig.core.store);
    let stuck = lock(&store);
    rig.advance(2 * HOUR);
    let (dropped, ended) = mpsc::channel();
    thread::spawn(move || {
        drop(rig);
        dropped.send(()).unwrap();
    });
    let returned = ended.recv_timeout(PATIENCE);
    drop(stuck);
    assert_eq!(returned, Ok(()), "it waits for the disk");
}

#[test]
fn a_dropped_core_still_stores_what_was_queued_for_the_disk() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.record(Inputs::Microphone);
    rig.play(&[Source::Microphone], SECOND);
    rig.commit(&[Source::Microphone]);
    rig.settled();
    let store = Arc::clone(&rig.core.store);
    let stuck = lock(&store);
    rig.advance(HOUR);
    rig.session_settled();
    lock(&rig.device(Source::Microphone)).play(rig.sim.now(), RATE);
    rig.core.woke();
    rig.session_settled();
    let sim = Arc::clone(&rig.sim);
    let dropping = thread::spawn(move || drop(rig));
    poll(
        || (sim.inputs.load(Ordering::SeqCst) == 0).then_some(()),
        || "the session thread never ended".into(),
    );
    drop(stuck);
    dropping.join().unwrap();
    drop(store);
    assert!(Rig::open(&profile).core.state().recovered.len() == 1);
    let committed: Vec<i64> = stored(&profile, "SELECT committed FROM session_inputs");
    assert_eq!(committed, [2 * 48_000]);
}

#[test]
fn quit_while_recording_saves_first() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.record(Inputs::Both);
    rig.play(&BOTH, 2 * SECOND);
    rig.core.quit();
    let state = rig.until("may exit", |s| s.may_exit);
    assert!(!state.meeting.indicator);
    let kind = state.meeting.outcome.as_ref().unwrap().kind;
    assert_eq!(kind, OutcomeKind::Saved);
    rig.core.start_meeting(setup("Late", Inputs::Both));
    assert_eq!(rig.core.state().meeting.phase, Phase::Idle);
    drop(rig);
    let sessions: Vec<String> = stored(&profile, "SELECT state || end_reason FROM sessions");
    assert_eq!(sessions, ["savedquit"]);
    assert!(Rig::open(&profile).core.state().recovered.is_empty());
}

#[test]
fn a_failed_write_ends_the_recording_at_the_last_saved_moment() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    rig.record(Inputs::Both);
    rig.play(&BOTH, SECOND);
    rig.commit(&BOTH);
    lock(&rig.core.store).fail_writes(true);
    rig.play(&BOTH, 2 * SECOND);
    let (kind, length) = rig.finished();
    assert_eq!(kind, OutcomeKind::Incomplete);
    assert_close(length, SECOND);
    assert!(!rig.core.state().meeting.indicator);
    drop(rig);
    let recovered = &Rig::open(&profile).core.state().recovered;
    assert_eq!(recovered.len(), 1);
    assert_close(recovered[0].length, SECOND);
}

#[test]
fn a_setup_that_cannot_be_saved_opens_no_input() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    lock(&rig.core.store).fail_writes(true);
    rig.core.start_meeting(setup("Weekly Sync", Inputs::Both));
    let state = rig.until("blocked", |s| s.meeting.problem.is_some());
    let blocker = Blocker::SetupNotSaved;
    assert_eq!(state.meeting.problem, Some(Problem::NotStarted { blocker }));
    assert_eq!(rig.opened(), 0);
    rig.released();
}

#[test]
fn a_blocked_input_is_named_and_nothing_opens_or_stays() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    let source = Source::SystemAudio;
    for (problem, blocker) in [
        (InputProblem::Denied, Blocker::PermissionDenied { source }),
        (InputProblem::NotConnected, Blocker::NotConnected { source }),
        (InputProblem::Unsupported, Blocker::DidNotOpen { source }),
        (InputProblem::Failed, Blocker::DidNotOpen { source }),
    ] {
        let check = Some(Err(problem));
        rig.script(source, Script { check, ..WORKS });
        rig.core.start_meeting(setup("Weekly Sync", Inputs::Both));
        let state = rig.until("blocked", |s| s.meeting.phase == Phase::Idle);
        assert_eq!(state.meeting.problem, Some(Problem::NotStarted { blocker }));
        assert_eq!(rig.opened(), 0);
        rig.released();
        rig.core.acknowledge(state.meeting.revision - 1);
        assert!(rig.core.state().meeting.problem.is_some());
        rig.core.acknowledge(state.meeting.revision);
        assert_eq!(rig.core.state().meeting.problem, None);
    }
    drop(rig);
    assert_eq!(stored::<i64>(&profile, "SELECT count(*) FROM notes"), [0]);
}

#[test]
fn stop_during_a_permission_prompt_releases_the_input() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    let check = None;
    rig.script(Source::Microphone, Script { check, ..WORKS });
    rig.core.start_meeting(setup("Weekly Sync", Inputs::Both));
    rig.wait("asked", || rig.sim.checks.load(Ordering::SeqCst) == 1);
    rig.core.stop_meeting();
    assert_eq!(rig.core.state().meeting.phase, Phase::Idle);
    rig.released();
    assert_eq!(rig.sim.checks.load(Ordering::SeqCst), 1);

    rig.script(Source::Microphone, WORKS);
    rig.record(Inputs::Both);
    assert_eq!(rig.opened(), 2);
}

#[test]
fn an_input_that_ends_leaves_a_gap_and_the_other_one_records() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    rig.record(Inputs::Both);
    rig.play(&BOTH, SECOND);
    (lock(&rig.device(Source::Microphone)).report)(InputEvent::Ended(EndCause::DeviceGone));
    rig.until("lost", |s| {
        let mut inputs = s.meeting.inputs.iter();
        inputs.any(|input| input.state == InputState::Lost)
    });
    rig.play(&[Source::SystemAudio], SECOND);
    assert_eq!(rig.stop().0, OutcomeKind::Saved);
    let outcome = rig.core.state().meeting.outcome.clone().unwrap();
    let [missing] = outcome.missing[..] else {
        panic!("{outcome:?}");
    };
    assert_eq!((missing.source, missing.whole), (Source::Microphone, false));
    assert_close(missing.length, SECOND);
    let note = rig.core.note(&outcome.saved.note).unwrap();
    assert_eq!(note.summary.sessions[0].missing, outcome.missing);
    drop(rig);
    let gaps = "SELECT source || reason || start_frame || '/' || (start_ns / 1000000) FROM gaps";
    assert_eq!(stored::<String>(&profile, gaps), ["micdevice48000/1000"]);
    assert_eq!(kept(&profile, "mic").len() as u64, RATE);
    assert_eq!(kept(&profile, "system").len() as u64, 2 * RATE);
}

#[test]
fn a_recording_that_a_fault_ended_is_incomplete_although_all_is_saved() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    let source = Source::Microphone;
    rig.record(Inputs::Microphone);
    rig.play(&[source], SECOND);
    (lock(&rig.device(source)).report)(InputEvent::Ended(EndCause::DeviceGone));
    let (kind, length) = rig.finished();
    assert_eq!(kind, OutcomeKind::Incomplete);
    assert_close(length, SECOND);
    drop(rig);
    let query =
        "SELECT state || end_reason || (SELECT committed FROM session_inputs) FROM sessions";
    let expected = ["recoverableinputs_lost48000"];
    assert_eq!(stored::<String>(&profile, query), expected);
}

#[test]
fn an_input_that_never_answers_may_be_open_and_never_records() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    let (source, opens) = (Source::Microphone, None);
    rig.script(source, Script { opens, ..WORKS });
    rig.core.start_meeting(setup("Weekly Sync", Inputs::Both));
    rig.wait("opening", || rig.opened() == 1);
    rig.after(OPEN_DEADLINE, "recording", |s| {
        s.meeting.phase == Phase::Recording
    });
    rig.play(&[Source::SystemAudio], SECOND);
    rig.stop();
    let state = rig.core.state();
    assert!(state.meeting.indicator && !state.meeting.can_start);
    let problem = Problem::InputMayBeOpen { source };
    assert_eq!(state.meeting.problem, Some(problem));
}

#[test]
fn an_input_that_does_not_close_is_not_called_off() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    let (source, closes) = (Source::Microphone, false);
    rig.script(source, Script { closes, ..WORKS });
    rig.record(Inputs::Both);
    rig.play(&BOTH, SECOND);
    rig.core.stop_meeting();
    let end = Some("stopping stopped 1000".to_owned());
    rig.wait("stored end", || lock(&rig.core.store).stored_end() == end);
    let state = rig.after(CLOSE_DEADLINE, "idle", |s| s.meeting.phase == Phase::Idle);
    assert!(state.meeting.indicator);
    let problem = Problem::InputMayBeOpen { source };
    assert_eq!(state.meeting.problem, Some(problem));
    (lock(&rig.device(source)).report)(InputEvent::Closed { overloads: 0 });
    rig.until("off", |s| !s.meeting.indicator && s.meeting.can_start);
    rig.released();
}

#[test]
fn a_switch_checks_first_then_saves_one_and_records_the_other() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.record(Inputs::Microphone);
    let destination = Destination {
        kind: SwitchKind::Meeting,
        setup: setup("Design Review", Inputs::Both),
    };
    let check = Some(Err(InputProblem::Denied));
    rig.script(Source::SystemAudio, Script { check, ..WORKS });
    rig.core.switch_meeting(Generation(1), destination.clone());
    let state = rig.until("refused", |s| s.meeting.problem.is_some());
    let blocked = matches!(state.meeting.problem, Some(Problem::SwitchBlocked { .. }));
    assert!(blocked && state.meeting.phase == Phase::Recording);
    rig.play(&[Source::Microphone], SECOND);

    rig.script(Source::SystemAudio, WORKS);
    rig.core.switch_meeting(Generation(1), destination);
    let state = rig.until("switched", |s| {
        s.meeting.generation == Generation(2) && s.meeting.phase == Phase::Recording
    });
    let title = &state.meeting.meeting.as_ref().unwrap().title;
    assert_eq!(title.as_str(), "Design Review");
    rig.play(&BOTH, SECOND);
    assert_eq!(rig.stop().0, OutcomeKind::Saved);
    rig.released();
    drop(rig);
    let sessions = "SELECT kind || state || end_reason FROM sessions ORDER BY rowid";
    let expected = ["startsavedswitched", "meetingsavedstopped"];
    assert_eq!(stored::<String>(&profile, sessions), expected);
    let committed = "SELECT sum(committed) FROM session_inputs GROUP BY session_id";
    let mut committed: Vec<i64> = stored(&profile, committed);
    committed.sort_unstable();
    assert_eq!(committed, [48_000, 96_000]);
}

#[test]
fn a_panel_that_waits_for_an_input_that_never_closes_can_be_hidden() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    let (source, closes) = (Source::Microphone, false);
    rig.script(source, Script { closes, ..WORKS });
    rig.record(Inputs::Microphone);
    rig.play(&[source], SECOND);
    let destination = Destination {
        kind: SwitchKind::Meeting,
        setup: setup("Design Review", Inputs::Microphone),
    };
    rig.core.switch_meeting(Generation(1), destination);
    rig.until("stopping", |s| s.meeting.phase == Phase::Stopping);
    let state = rig.after(CLOSE_DEADLINE, "saved", |s| s.meeting.outcome.is_some());
    let may_be_open = Some(Problem::InputMayBeOpen { source });
    assert_eq!(state.meeting.problem, may_be_open);

    let mut state = state;
    for _ in 0..100 {
        rig.core.acknowledge(state.meeting.revision);
        state = rig.core.state();
        if state.meeting.outcome.is_none() {
            break;
        }
    }
    assert_eq!(state.meeting.outcome, None);
    assert_eq!(state.meeting.problem, may_be_open);
    assert_eq!(state.panel.presentation, Presentation::Visible);
    let panel = rig.core.panel_event(PanelEvent::Hide);
    assert_eq!(panel.presentation, Presentation::HiddenByUser);

    (lock(&rig.device(source)).report)(InputEvent::Closed { overloads: 0 });
    let state = rig.until("told", |s| {
        matches!(s.meeting.problem, Some(Problem::NextNotStarted { .. }))
    });
    assert_eq!(state.panel.presentation, Presentation::HiddenByUser);
    rig.core.acknowledge(state.meeting.revision);
    let presentation = rig.core.state().panel.presentation;
    assert_eq!(presentation, Presentation::NoMeeting);
}

#[test]
fn a_finished_note_records_again() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.record(Inputs::Both);
    rig.play(&BOTH, SECOND);
    rig.stop();
    let state = rig.core.state();
    let note = state.meeting.outcome.as_ref().unwrap().saved.note;
    let again = setup("Weekly Sync", Inputs::Both);
    rig.core.resume_meeting(note, again);
    rig.until("recording", |s| s.meeting.phase == Phase::Recording);
    rig.play(&BOTH, SECOND);
    assert_eq!(rig.stop().0, OutcomeKind::Saved);
    drop(rig);
    let sessions = "SELECT ordinal || kind || state FROM sessions ORDER BY rowid";
    let expected = ["1startsaved", "2resumesaved"];
    assert_eq!(stored::<String>(&profile, sessions), expected);
    assert_eq!(stored::<i64>(&profile, "SELECT count(*) FROM notes"), [1]);
}

#[test]
fn due_audio_is_deleted_every_hour_and_a_failure_is_shown() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    rig.record(Inputs::Microphone);
    rig.play(&[Source::Microphone], SECOND);
    rig.stop();
    let mut files = fs::read_dir(profile.path().join(MEDIA_DIR)).unwrap();
    let file = files.next().unwrap().unwrap().path();
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    rig.advance(7 * 24 * HOUR);
    rig.until("reported", |s| s.undeleted_audio == 1);
    fs::remove_dir(&file).unwrap();
    fs::write(&file, "audio").unwrap();
    let hour = u64::try_from(HOUR.as_nanos()).unwrap();
    rig.sim.now.fetch_add(hour, Ordering::SeqCst);
    rig.record(Inputs::Microphone);
    rig.until("deleted", |s| s.undeleted_audio == 0);
    assert!(!file.exists());
}

#[test]
fn audio_that_the_store_does_not_know_is_kept_and_shown_once_per_recording() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    rig.record(Inputs::Both);
    rig.play(&BOTH, SECOND);
    rig.stop();
    assert_eq!(rig.core.state().kept_audio, []);
    drop(rig);
    fs::remove_file(profile.path().join(DATABASE_FILE)).unwrap();
    let rig = Rig::open(&profile);
    let state = rig.core.state();
    let [
        KeptAudio {
            last_written: Some(_),
            bytes,
        },
    ] = state.kept_audio[..]
    else {
        panic!("{state:?}");
    };
    assert_eq!(bytes, 2 * (HEADER as u64 + 2 * RATE));
    rig.advance(365 * 24 * HOUR);
    rig.record(Inputs::Both);
    rig.stop();
    drop(rig);
    let files = fs::read_dir(profile.path().join(MEDIA_DIR)).unwrap();
    assert_eq!(files.count(), 2);
}

#[test]
fn audio_that_expires_while_the_app_runs_is_no_longer_shown() {
    let profile = TempDir::new().unwrap();
    let rig = Rig::open(&profile);
    rig.keep_audio();
    rig.record(Inputs::Microphone);
    rig.play(&[Source::Microphone], SECOND);
    rig.stop();
    drop(rig);
    let mut files = fs::read_dir(profile.path().join(MEDIA_DIR)).unwrap();
    let file = files.next().unwrap().unwrap().path();
    let mut audio = fs::read(&file).unwrap();
    audio.resize(audio.len() + 20 * 2 * RATE as usize, 7);
    fs::write(&file, audio).unwrap();

    let rig = Rig::open(&profile);
    assert_eq!(rig.core.state().kept_audio.len(), 1);
    rig.advance(7 * 24 * HOUR + HOUR);
    rig.until("no longer shown", |s| s.kept_audio.is_empty());
    assert!(!file.exists());
}

#[test]
fn a_client_may_call_the_core_while_it_wakes_and_hears_nothing_after_it_left() {
    let profile = TempDir::new().unwrap();
    let rig = Arc::new(Rig::open(&profile));
    let (seen, states) = mpsc::channel();
    let subscription = rig.core.on_change({
        let rig = Arc::downgrade(&rig);
        move || {
            if let Some(rig) = rig.upgrade() {
                let _ = rig.core.panel_event(PanelEvent::Hide);
                let _ = rig.core.set_hide_shortcut(None);
                let _ = seen.send(rig.core.state());
            }
        }
    });
    rig.record(Inputs::Both);
    let mut last = 0;
    loop {
        let state = states.recv_timeout(PATIENCE).expect("no wake");
        assert!(state.revision >= last);
        last = state.revision;
        if state.meeting.phase == Phase::Recording {
            break;
        }
    }
    subscription.cancel();
    while states.try_recv().is_ok() {}
    rig.stop();
    assert!(states.try_recv().is_err());
}

#[test]
fn an_app_without_capture_is_told_so() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    core.start_meeting(setup("Weekly Sync", Inputs::Microphone));
    poll(
        || (core.state().meeting.phase == Phase::Idle).then_some(()),
        || "never idle".into(),
    );
    let source = Source::Microphone;
    let blocker = Blocker::DidNotOpen { source };
    let problem = Some(Problem::NotStarted { blocker });
    assert_eq!(core.state().meeting.problem, problem);
}

#[test]
fn recording_child() {
    let Some(profile) = std::env::var_os(PROFILE) else {
        return;
    };
    let profile = Path::new(&profile);
    let rig = Rig::open_at(profile);
    rig.keep_audio();
    rig.record(Inputs::Both);
    rig.play(&BOTH, 2 * SECOND);
    rig.commit(&BOTH);
    fs::write(profile.join("committed"), "").unwrap();
    let limit = Instant::now() + PATIENCE;
    while Instant::now() < limit {
        rig.play(&BOTH, SECOND);
        #[expect(clippy::disallowed_methods, reason = "paces the device that plays")]
        thread::sleep(5 * MS);
    }
}

#[test]
fn a_killed_process_loses_only_what_was_not_committed() {
    for round in 0..5 {
        let profile = TempDir::new().unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "runtime::tests::recording_child"])
            .env(PROFILE, profile.path())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        poll(
            || profile.path().join("committed").exists().then_some(()),
            || "the child never committed".into(),
        );
        #[expect(clippy::disallowed_methods, reason = "varies the moment of the kill")]
        thread::sleep(7 * round * MS);
        child.kill().unwrap();
        child.wait().unwrap();

        let rig = Rig::open(&profile);
        let state = rig.core.state();
        let [Recovered { kind, length }] = state.recovered[..] else {
            panic!("{state:?}");
        };
        assert_eq!(kind, OutcomeKind::Incomplete);
        assert!(length + MS > 2 * SECOND, "{length:?}");
        assert!(!state.meeting.indicator && state.meeting.phase == Phase::Idle);
        assert_eq!(rig.sim.checks.load(Ordering::SeqCst), 0);
        drop(rig);
        for source in NAMES {
            let kept = kept(&profile, source);
            let query = format!("SELECT committed FROM session_inputs WHERE source = '{source}'");
            let committed: Vec<i64> = stored(&profile, &query);
            assert!(kept.len() as u64 >= committed[0].cast_unsigned());
            assert!(committed[0].cast_unsigned() >= 2 * RATE);
            let frames: Vec<u64> = (0..2 * RATE).collect();
            assert_eq!(kept[..frames.len()], values(&frames));
        }
    }
}
