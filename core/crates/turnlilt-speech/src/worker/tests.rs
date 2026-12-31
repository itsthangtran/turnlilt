//! The worker with a scripted engine. Loud audio is speech, a murmur is almost speech, and the text of a segment is its length
//! in tenths of a second up to its last sound, so each test can see which audio arrived.

use std::iter;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};

use turnlilt_core::speech::SPEECH_DEADLINE;

use super::*;
use crate::Words;

const MIC: Source = Source::Microphone;
const SYSTEM: Source = Source::SystemAudio;
const FIRST: Generation = Generation(1);
/// A tenth of a second at 16 kHz.
const TENTH: usize = 1600;

#[derive(Default)]
struct Script {
    /// Every call takes until its limit, or until this ends.
    hangs: AtomicBool,
    /// Every call answers, one second after its limit.
    late: AtomicBool,
    /// The engine refuses segments of this many tenths.
    refuses: AtomicU32,
    /// So many of the next calls fail at once.
    crashes: AtomicU32,
    /// Every call fails at once.
    broken: AtomicBool,
    /// Speech is found but not recognized.
    speechless: AtomicBool,
    /// Recognizing takes at least this many milliseconds.
    takes: AtomicU32,
    /// So many times it should recognize speech, also when that failed.
    asked: AtomicU32,
    /// The engine crashes whenever it should recognize speech.
    dies_of_speech: AtomicBool,
    /// So many of the next loads crash.
    load_crashes: AtomicU32,
    /// It cannot start.
    missing: AtomicBool,
    /// Loading takes until its limit, or until this ends.
    loads_slowly: AtomicBool,
    loads: AtomicU32,
    released: AtomicU32,
    /// What [`Meeting::say`] says. While there is any, the engine hears these words, and not the
    /// length of the audio.
    said: Mutex<Vec<String>>,
    /// It gives this much too many times, or none.
    times: Mutex<Times>,
}

#[derive(Default, Clone, Copy)]
enum Times {
    #[default]
    Right,
    Late(u32),
    OneTooMany,
    Missing,
}

/// The level of a word says which one it is.
const FIRST_WORD: f32 = 0.2;
const NEXT_WORD: f32 = 0.001;

fn set(flag: &AtomicBool, value: bool) {
    flag.store(value, Ordering::Relaxed);
}

/// Waits while the flag is set and the limit allows it.
fn wait_while(flag: &AtomicBool, limit: &Limit) {
    while flag.load(Ordering::Relaxed) && !limit.left().is_zero() {
        thread::sleep(limit.left().min(Duration::from_millis(5)));
    }
}

fn count_down(left: &AtomicU32) -> bool {
    left.try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
        left.checked_sub(1)
    })
    .is_ok()
}

struct Scripted(Arc<Script>);

impl Scripted {
    fn answer<T>(&self, limit: &Limit, value: T) -> Result<T, Failure> {
        if count_down(&self.0.crashes) || self.0.broken.load(Ordering::Relaxed) {
            return Err(Failure::Lost);
        }
        if self.0.late.load(Ordering::Relaxed) {
            wait_while(&self.0.late, limit);
            thread::sleep(Duration::from_secs(1));
            return Ok(value);
        }
        wait_while(&self.0.hangs, limit);
        if self.0.hangs.load(Ordering::Relaxed) {
            return Err(Failure::Lost);
        }
        Ok(value)
    }
}

impl Engine for Scripted {
    fn load(&mut self, limit: &Limit) -> bool {
        self.0.loads.fetch_add(1, Ordering::Relaxed);
        wait_while(&self.0.loads_slowly, limit);
        !count_down(&self.0.load_crashes)
            && !self.0.loads_slowly.load(Ordering::Relaxed)
            && !self.0.missing.load(Ordering::Relaxed)
    }

    fn detect(
        &mut self,
        _: u32,
        _: bool,
        audio: &[f32],
        limit: &Limit,
    ) -> Result<Vec<f32>, Failure> {
        let loud = |frame: &[f32; DETECTOR_FRAME]| {
            let above = |level| frame.iter().any(|x| x.abs() > level);
            match (above(0.1), above(0.05)) {
                (true, _) => 1.0,
                (_, true) => (SPEECH + QUIET) / 2.0,
                _ => 0.0,
            }
        };
        self.answer(
            limit,
            audio
                .as_chunks::<DETECTOR_FRAME>()
                .0
                .iter()
                .map(loud)
                .collect(),
        )
    }

    fn transcribe(
        &mut self,
        audio: &[f32],
        language: Option<&str>,
        limit: &Limit,
    ) -> Result<Words, Failure> {
        let sounds = audio.iter().rposition(|x| *x != 0.0).map_or(0, |at| at + 1);
        let tenths = (sounds / TENTH) as u32;
        let refused = tenths == self.0.refuses.load(Ordering::Relaxed)
            || self.0.speechless.load(Ordering::Relaxed);
        self.0.asked.fetch_add(1, Ordering::Release);
        if refused {
            return Err(Failure::Refused);
        }
        thread::sleep(self.0.takes.load(Ordering::Relaxed) * MS);
        if self.0.dies_of_speech.load(Ordering::Relaxed) {
            return Err(Failure::Lost);
        }
        let said = self.0.said.lock().unwrap();
        let mut words = Words {
            text: tenths.to_string().into(),
            language: language.map(str::to_owned),
            times: Vec::new(),
        };
        if !said.is_empty() {
            (words.text, words.times) = hear_words(audio, &said);
        }
        drop(said);
        match *self.0.times.lock().unwrap() {
            Times::Right => {}
            Times::Late(by) => (words.times.iter_mut()).for_each(|it| *it = (it.0 + by, it.1 + by)),
            Times::OneTooMany => words.times.push((0, 0)),
            Times::Missing => words.times.clear(),
        }
        self.answer(limit, words)
    }

    fn release(&mut self) {
        self.0.released.fetch_add(1, Ordering::Relaxed);
    }
}

/// The words in the audio, also those of which only a part is there, and their times.
fn hear_words(audio: &[f32], said: &[String]) -> (UserText, Vec<(u32, u32)>) {
    let (mut text, mut times) = (Vec::new(), Vec::new());
    let mut at = 0;
    for part in audio.chunk_by(|a, b| a == b) {
        let from = at;
        at += part.len();
        if part[0] > 0.1 {
            let index = ((part[0] - FIRST_WORD) / NEXT_WORD).round();
            text.push(said[index as usize].as_str());
            times.push(((from / 16) as u32, (at / 16) as u32));
        }
    }
    (text.join(" ").into(), times)
}

struct Meeting {
    worker: SpeechWorker,
    script: Arc<Script>,
    events: Receiver<SpeechEvent>,
    /// Next frame of each source.
    at: [u64; 2],
}

/// Tenths of a second of speech, soft speech, a sound that may be speech, or silence.
#[derive(Clone, Copy)]
enum Sound {
    Speech(usize),
    Soft(usize),
    Murmur(usize),
    Quiet(usize),
}
use Sound::{Murmur, Quiet, Soft, Speech as Talk};

impl Sound {
    fn level(self) -> (f32, usize) {
        match self {
            Talk(tenths) => (0.5, tenths),
            Soft(tenths) => (0.2, tenths),
            Murmur(tenths) => (0.07, tenths),
            Quiet(tenths) => (0.0, tenths),
        }
    }
}

fn sink() -> (SpeechSink, Receiver<SpeechEvent>) {
    let (events, received) = mpsc::channel();
    (Box::new(move |event| drop(events.send(event))), received)
}

fn worker() -> (SpeechWorker, Arc<Script>) {
    worker_with(CALL_LIMIT, RETRY_AFTER)
}

/// For a test that waits until one of them is over.
fn worker_with(call_limit: Duration, retry_after: Duration) -> (SpeechWorker, Arc<Script>) {
    let script = Arc::new(Script::default());
    let engine = Scripted(Arc::clone(&script));
    let worker = SpeechWorker::with_limits(engine, call_limit, retry_after).unwrap();
    (worker, script)
}

fn prepare(worker: &SpeechWorker) -> Receiver<bool> {
    let (answer, answered) = mpsc::channel();
    worker.prepare(Box::new(move |works| {
        let _ = answer.send(works);
    }));
    answered
}

const SOON: Duration = Duration::from_secs(1);
/// A pause or a deadline that a test waits for. A busy Mac does everything else in less.
const PAUSE: Duration = Duration::from_secs(2);

impl Meeting {
    fn new(sources: &[Source]) -> Self {
        Self::begin(worker(), sources)
    }

    fn begin((worker, script): (SpeechWorker, Arc<Script>), sources: &[Source]) -> Self {
        let (sink, events) = sink();
        let inputs: Vec<_> = sources.iter().map(|&source| (source, RATE)).collect();
        worker.begin(FIRST, &inputs, Some("vi"), sink);
        Self {
            worker,
            script,
            events,
            at: [0; 2],
        }
    }

    /// The engine loads until the test ends that. Up to 40 s of each source wait for it.
    fn loading(sources: &[Source]) -> Self {
        let (worker, script) = worker();
        set(&script.loads_slowly, true);
        let meeting = Self::begin((worker, script), sources);
        let end = Instant::now() + SOON;
        while meeting.script.loads.load(Ordering::Relaxed) == 0 {
            assert!(Instant::now() < end, "no load");
            thread::yield_now();
        }
        meeting
    }

    /// The microphone hears all of this at once.
    fn all_at_once(sounds: &[Sound]) -> Self {
        let mut meeting = Self::loading(&[MIC]);
        meeting.hear(MIC, sounds);
        set(&meeting.script.loads_slowly, false);
        meeting
    }

    /// The microphone hears this in one piece, long enough for the next partial. Waits for the text
    /// of all of it.
    fn hear_and_read(&mut self, sounds: &[Sound], events: &mut Vec<SpeechEvent>) {
        let samples: Vec<_> = (sounds.iter())
            .flat_map(|sound| {
                let (level, tenths) = sound.level();
                iter::repeat_n(level, tenths * TENTH)
            })
            .collect();
        let at = &mut self.at[0];
        (self.worker).feed(FIRST, MIC, *at, Duration::ZERO, &samples);
        *at += samples.len() as u64;
        loop {
            let event = self.events.recv_timeout(5 * SOON).expect("no text");
            let done =
                matches!(event, SpeechEvent::Revised { end_frame, .. } if end_frame == self.at[0]);
            events.push(event);
            if done {
                return;
            }
        }
    }

    fn hear(&mut self, source: Source, sounds: &[Sound]) {
        for sound in sounds {
            let (level, tenths) = sound.level();
            for _ in 0..tenths {
                let at = &mut self.at[source as usize];
                self.worker
                    .feed(FIRST, source, *at, Duration::ZERO, &[level; TENTH]);
                *at += TENTH as u64;
            }
        }
    }

    /// The microphone hears these words, 0.3 s each. The engine keeps up.
    fn say(&mut self, words: &str) {
        for word in words.split_whitespace() {
            let index = {
                let mut said = self.script.said.lock().unwrap();
                said.push(word.into());
                said.len() - 1
            };
            let samples = [FIRST_WORD + index as f32 * NEXT_WORD; 3 * TENTH];
            (self.worker).feed(FIRST, MIC, self.at[0], Duration::ZERO, &samples);
            self.at[0] += samples.len() as u64;
            thread::sleep(20 * MS);
        }
        settle();
    }

    /// The microphone hears all of this in one piece, so one answer has it. "…" is a short pause.
    fn say_at_once(&mut self, words: &str) {
        let mut samples = Vec::new();
        let mut said = self.script.said.lock().unwrap();
        for word in words.split_whitespace() {
            if word == "…" {
                samples.extend([0.0; 3 * TENTH]);
            } else {
                samples.extend([FIRST_WORD + said.len() as f32 * NEXT_WORD; 3 * TENTH]);
                said.push(word.into());
            }
        }
        drop(said);
        (self.worker).feed(FIRST, MIC, self.at[0], Duration::ZERO, &samples);
        self.at[0] += samples.len() as u64;
        settle();
    }

    /// The next statement about the engine, while the meeting runs.
    fn engine_works(&self, within: Duration) -> Option<bool> {
        let end = Instant::now() + within;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if let SpeechEvent::Engine { works } = self.events.recv_timeout(left).ok()? {
                return Some(works);
            }
        }
    }

    fn cutoff(&self, source: Source) -> Cutoff {
        Cutoff {
            source,
            frames: self.at[source as usize],
        }
    }

    fn stop(&self, sources: &[Source]) {
        self.stop_within(sources, SPEECH_DEADLINE);
    }

    fn stop_within(&self, sources: &[Source], within: Duration) {
        let cutoffs: Vec<_> = sources.iter().map(|&s| self.cutoff(s)).collect();
        self.worker.stop(FIRST, &cutoffs, within);
    }

    /// Everything up to and including the end. Also checks the rules that hold for every meeting.
    fn rest(&self) -> Vec<SpeechEvent> {
        self.rest_after(Vec::new())
    }

    fn rest_after(&self, mut events: Vec<SpeechEvent>) -> Vec<SpeechEvent> {
        while !matches!(events.last(), Some(SpeechEvent::Ended { .. })) {
            let limit = SPEECH_DEADLINE + Duration::from_secs(5);
            events.push(self.events.recv_timeout(limit).expect("no end"));
        }
        check(&events);
        assert!(self.events.recv_timeout(Duration::from_millis(50)).is_err());
        events
    }
}

/// One open segment per source, rising revisions, one final, no speech in what was settled, and no
/// audio in two gaps or in a gap and a sentence with words.
fn check(events: &[SpeechEvent]) {
    for source in [MIC, SYSTEM] {
        let mut missing: Vec<_> = (events.iter())
            .filter_map(|event| match event {
                SpeechEvent::Gap {
                    source: of,
                    start_frame,
                    end_frame,
                    ..
                } if *of == source => Some((*start_frame, *end_frame)),
                _ => None,
            })
            .collect();
        missing.sort_unstable();
        assert!(
            missing.iter().all(|(start, end)| start < end),
            "{missing:?}"
        );
        assert!(missing.is_sorted_by(|a, b| a.1 <= b.0), "{missing:?}");
        for (start, end) in sentences(events, source) {
            let apart = |gap: &(u64, u64)| gap.1 <= start || end <= gap.0;
            assert!(missing.iter().all(apart), "{start}..{end}: {missing:?}");
        }
    }
    let mut open = [None::<(u32, u32)>; 2];
    let mut heard = [0; 2];
    let mut next = [0; 2];
    for event in events {
        match event {
            SpeechEvent::Opened {
                source,
                segment,
                start_frame,
            } => {
                let i = *source as usize;
                assert!(open[i].is_none(), "{event:?}: another one is open");
                assert_eq!(*segment, next[i], "{event:?}");
                assert!(*start_frame >= heard[i], "{event:?}: heard already");
                next[i] += 1;
                open[i] = Some((*segment, 0));
            }
            SpeechEvent::Revised {
                source,
                segment,
                revision,
                end_frame,
                is_final,
                ..
            } => {
                let i = *source as usize;
                let (current, last) = open[i].unwrap_or_else(|| panic!("{event:?}: not open"));
                assert_eq!((*segment, *revision), (current, last + 1), "{event:?}");
                open[i] = (!is_final).then_some((current, *revision));
                if *is_final {
                    heard[i] = *end_frame;
                }
            }
            SpeechEvent::Heard {
                source,
                through_frame,
            } => {
                let i = *source as usize;
                assert!(open[i].is_none(), "{event:?}: a segment is open");
                assert!(*through_frame >= heard[i], "{event:?}");
                heard[i] = *through_frame;
            }
            SpeechEvent::Engine { .. } | SpeechEvent::Gap { .. } | SpeechEvent::Ended { .. } => {}
        }
    }
}

/// Where each final with words begins and ends.
fn sentences(events: &[SpeechEvent], wanted: Source) -> Vec<(u64, u64)> {
    let mut start = 0;
    let mut sentences = Vec::new();
    for event in events {
        match event {
            SpeechEvent::Opened {
                source,
                start_frame,
                ..
            } if *source == wanted => start = *start_frame,
            SpeechEvent::Revised {
                source,
                end_frame,
                text,
                is_final: true,
                ..
            } if *source == wanted && !text.as_str().is_empty() => {
                sentences.push((start, *end_frame));
            }
            _ => {}
        }
    }
    sentences
}

fn finals(events: &[SpeechEvent], wanted: Source) -> Vec<&str> {
    let text = |event| match event {
        &SpeechEvent::Revised {
            source,
            ref text,
            is_final: true,
            ..
        } if source == wanted => Some(text.as_str()),
        _ => None,
    };
    events.iter().filter_map(text).collect()
}

fn gaps(events: &[SpeechEvent]) -> Vec<(u64, u64, SpeechGap)> {
    let gap = |event: &SpeechEvent| match *event {
        SpeechEvent::Gap {
            start_frame,
            end_frame,
            reason,
            ..
        } => Some((start_frame, end_frame, reason)),
        _ => None,
    };
    events.iter().filter_map(gap).collect()
}

fn engine_states(events: &[SpeechEvent]) -> Vec<bool> {
    let state = |event: &SpeechEvent| match event {
        SpeechEvent::Engine { works } => Some(*works),
        _ => None,
    };
    events.iter().filter_map(state).collect()
}

fn completed(events: &[SpeechEvent]) -> bool {
    matches!(events.last(), Some(SpeechEvent::Ended { complete: true }))
}

/// Waits until the thread has nothing left to do with what it was given.
fn settle() {
    thread::sleep(Duration::from_millis(100));
}

#[test]
fn both_sources_get_one_final_per_segment() {
    let mut meeting = Meeting::new(&[MIC, SYSTEM]);
    meeting.hear(MIC, &[Quiet(10), Talk(10), Quiet(10), Talk(20), Quiet(10)]);
    meeting.hear(SYSTEM, &[Talk(30), Quiet(30)]);
    meeting.stop(&[MIC, SYSTEM]);
    let events = meeting.rest();
    // The speech, and 0.3 s before it where there is some.
    assert_eq!(finals(&events, MIC), ["13", "23"]);
    assert_eq!(finals(&events, SYSTEM), ["30"]);
    assert_eq!(gaps(&events), []);
    assert!(completed(&events));
}

#[test]
fn text_appears_while_someone_still_speaks() {
    let mut meeting = Meeting::new(&[MIC]);
    for _ in 0..30 {
        meeting.hear(MIC, &[Talk(1)]);
        thread::sleep(Duration::from_millis(5));
    }
    settle();
    let early: Vec<_> = meeting.events.try_iter().collect();
    let partials = early.iter().filter(|event| {
        matches!(event, SpeechEvent::Revised { is_final: false, language: Some(language), .. } if language == "vi")
    });
    assert!((1..=5).contains(&partials.count()), "{early:?}");
    meeting.stop(&[MIC]);
    let last = meeting.events.recv_timeout(SPEECH_DEADLINE).unwrap();
    assert!(
        matches!(&last, SpeechEvent::Revised { is_final: true, text, .. } if text.as_str() == "30"),
        "{last:?}"
    );
}

/// How often the open segments got new text.
fn partials(events: &[SpeechEvent]) -> usize {
    let partial = |event: &&SpeechEvent| {
        matches!(
            event,
            SpeechEvent::Revised {
                is_final: false,
                ..
            }
        )
    };
    events.iter().filter(partial).count()
}

#[test]
fn the_first_text_of_a_segment_comes_after_a_second() {
    for (tenths, expected) in [(9, 0), (10, 1)] {
        let mut meeting = Meeting::new(&[MIC]);
        let mut events = Vec::new();
        if expected == 0 {
            meeting.hear(MIC, &[Talk(tenths)]);
            settle();
        } else {
            meeting.hear_and_read(&[Talk(tenths)], &mut events);
        }
        meeting.stop(&[MIC]);
        let events = meeting.rest_after(events);
        assert_eq!(partials(&events), expected, "{events:?}");
    }
}

#[test]
fn after_a_slow_partial_the_next_one_waits_longer() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.script.takes.store(300, Ordering::Relaxed);
    let mut events = Vec::new();
    meeting.hear_and_read(&[Talk(10)], &mut events);
    // Four times 0.3 s have to pass, and this is less.
    meeting.hear(MIC, &[Talk(11)]);
    settle();
    meeting.stop(&[MIC]);
    let events = meeting.rest_after(events);
    assert_eq!(partials(&events), 1, "{events:?}");
    assert_eq!(finals(&events, MIC), ["21"]);
}

#[test]
fn after_a_failed_partial_only_the_final_is_tried() {
    let mut meeting = Meeting::new(&[MIC]);
    set(&meeting.script.speechless, true);
    meeting.hear(MIC, &[Talk(10)]);
    let end = Instant::now() + 5 * SOON;
    // A failed call is tried twice.
    while meeting.script.asked.load(Ordering::Acquire) < 2 {
        assert!(Instant::now() < end, "no partial");
        thread::yield_now();
    }
    set(&meeting.script.speechless, false);
    meeting.hear(MIC, &[Talk(20)]);
    settle();
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    assert_eq!(partials(&events), 0, "{events:?}");
    assert_eq!(finals(&events, MIC), ["30"]);
}

#[test]
fn waiting_audio_goes_before_a_partial() {
    let mut meeting = Meeting::new(&[MIC, SYSTEM]);
    set(&meeting.script.hangs, true);
    // All of it waits before the engine answers for the first time.
    for source in [MIC, SYSTEM] {
        after_loss(&mut meeting, source, Duration::ZERO, 0.5, 10 * TENTH);
    }
    set(&meeting.script.hangs, false);
    let mut opened = 0;
    loop {
        match meeting.events.recv_timeout(5 * SOON).expect("no text") {
            SpeechEvent::Opened { .. } => opened += 1,
            SpeechEvent::Revised { .. } => break,
            _ => {}
        }
    }
    assert_eq!(opened, 2, "text came while the other source waited");
}

/// While both sources speak without a pause. Checks the rule, not a running worker.
#[test]
fn a_slow_engine_gives_text_less_often_and_keeps_half_of_the_time_for_finals() {
    let seconds = |cost: Duration| pause_after(cost) as f64 / f64::from(RATE);
    for fast in [Duration::ZERO, 60 * MS, 125 * MS] {
        assert_eq!(seconds(fast), 0.5, "{fast:?}");
    }
    for slow in [200 * MS, 600 * MS, 2000 * MS] {
        // Both sources speak, and each partial takes this long.
        let share = 2.0 * slow.as_secs_f64() / seconds(slow);
        assert!((0.49..=0.501).contains(&share), "{slow:?}: {share}");
    }
}

#[test]
fn after_stop_all_time_goes_to_finals() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.hear(MIC, &[Talk(10)]);
    settle();
    let mut cutoff = meeting.cutoff(MIC);
    cutoff.frames += 20 * TENTH as u64;
    meeting.worker.stop(FIRST, &[cutoff], SPEECH_DEADLINE);
    settle();
    meeting.events.try_iter().for_each(drop);
    meeting.hear(MIC, &[Talk(15)]);
    settle();
    let after: Vec<_> = meeting.events.try_iter().collect();
    assert_eq!(after, [], "a partial after Stop");
    meeting.hear(MIC, &[Talk(5)]);
    let last = meeting.events.recv_timeout(SPEECH_DEADLINE).unwrap();
    assert!(
        matches!(&last, SpeechEvent::Revised { is_final: true, text, .. } if text.as_str() == "30"),
        "{last:?}"
    );
}

#[test]
fn the_last_words_before_stop_are_recognized_up_to_the_cutoff() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.hear(MIC, &[Quiet(10), Talk(10)]);
    // Stop comes while the last frames are still on their way.
    let mut cutoff = meeting.cutoff(MIC);
    cutoff.frames += 5 * TENTH as u64 + 100;
    meeting.worker.stop(FIRST, &[cutoff], SPEECH_DEADLINE);
    settle();
    meeting.hear(MIC, &[Talk(5)]);
    (meeting.worker).feed(FIRST, MIC, meeting.at[0], Duration::ZERO, &[0.5; 100]);
    let events = meeting.rest();
    assert_eq!(finals(&events, MIC), ["18"]);
    let end = events.iter().find_map(|event| match event {
        SpeechEvent::Revised {
            end_frame,
            is_final: true,
            ..
        } => Some(*end_frame),
        _ => None,
    });
    assert_eq!(end, Some(cutoff.frames));
    assert!(completed(&events));
}

/// Start and end of each segment of the microphone, in frames.
fn parts(events: &[SpeechEvent]) -> Vec<(u64, u64)> {
    let ends = events.iter().filter_map(|event| match *event {
        SpeechEvent::Revised {
            source: MIC,
            end_frame,
            is_final: true,
            ..
        } => Some(end_frame),
        _ => None,
    });
    starts(events, MIC).into_iter().zip(ends).collect()
}

/// Every frame up to the end is in exactly one segment.
fn assert_whole(parts: &[(u64, u64)], end: u64) {
    assert_eq!(parts[0].0, 0, "{parts:?}");
    assert!(
        parts.windows(2).all(|two| two[0].1 == two[1].0),
        "{parts:?}"
    );
    assert_eq!(parts[parts.len() - 1].1, end, "{parts:?}");
}

/// The texts that say that the speaker had just paused.
fn at_pauses(events: &[SpeechEvent]) -> Vec<&str> {
    let text = |event| match event {
        &SpeechEvent::Revised {
            ref text,
            at_pause: true,
            is_final,
            ..
        } => {
            assert!(!is_final, "{event:?}");
            Some(text.as_str())
        }
        _ => None,
    };
    events.iter().filter_map(text).collect()
}

#[test]
fn a_short_pause_is_read_at_once_and_the_final_needs_no_other_call() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.say("Can we move it?");
    let mut events: Vec<_> = meeting.events.try_iter().collect();
    assert_eq!(at_pauses(&events), [""; 0], "nobody paused");
    meeting.hear(MIC, &[Quiet(3)]);
    settle();
    let asked = meeting.script.asked.load(Ordering::Relaxed);
    events.extend(meeting.events.try_iter());
    assert_eq!(at_pauses(&events), ["Can we move it?"]);
    assert_eq!(finals(&events, MIC), [""; 0]);
    meeting.hear(MIC, &[Quiet(10)]);
    settle();
    meeting.stop(&[MIC]);
    let events = meeting.rest_after(events);
    assert_eq!(finals(&events, MIC), ["Can we move it?"]);
    assert_eq!(at_pauses(&events).len(), 1, "once per pause: {events:?}");
    assert_eq!(meeting.script.asked.load(Ordering::Relaxed), asked);
    let language = |event: &SpeechEvent| match event {
        SpeechEvent::Revised { language, .. } => language.as_deref() == Some("vi"),
        _ => true,
    };
    assert!(events.iter().all(language), "{events:?}");
}

#[test]
fn words_after_a_short_pause_are_in_the_final() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.say("We can");
    meeting.hear(MIC, &[Quiet(3)]);
    settle();
    // Fewer than a partial waits for, and no pause after them.
    meeting.say("go");
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    assert_eq!(at_pauses(&events), ["We can"]);
    assert_eq!(finals(&events, MIC), ["We can go"]);
}

#[test]
fn a_pause_that_is_over_before_it_was_read_marks_nothing() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.say_at_once("We can … go on now");
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    assert_eq!(finals(&events, MIC), ["We can go on now"]);
    assert_eq!(partials(&events), 1, "{events:?}");
    assert_eq!(at_pauses(&events), [""; 0]);
}

#[test]
fn a_pause_right_after_a_finished_sentence_marks_the_words_after_it() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.say_at_once("The budget is too high. We wait …");
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    assert_eq!(finals(&events, MIC), ["The budget is too high.", "We wait"]);
    assert_eq!(at_pauses(&events), ["We wait"]);
}

#[test]
fn a_failed_read_at_a_pause_loses_nothing_and_does_not_count() {
    for recovers in [true, false] {
        let mut meeting = Meeting::new(&[MIC]);
        set(&meeting.script.speechless, true);
        meeting.say("We can");
        meeting.hear(MIC, &[Quiet(3)]);
        settle();
        assert!(meeting.script.asked.load(Ordering::Relaxed) > 0, "not read");
        set(&meeting.script.speechless, !recovers);
        meeting.hear(MIC, &[Quiet(10)]);
        settle();
        meeting.stop(&[MIC]);
        let events = meeting.rest();
        let expected = if recovers { "We can" } else { "" };
        assert_eq!(finals(&events, MIC), [expected]);
        assert_eq!(gaps(&events).is_empty(), recovers);
        assert_eq!(engine_states(&events), [true], "one sentence says little");
    }
}

#[test]
fn a_cut_in_an_earlier_pause_leaves_out_the_words_after_it() {
    let mut meeting = Meeting::new(&[MIC]);
    let mut events = Vec::new();
    // The limit comes in the second pause, after that was read, and the cut goes into the first.
    meeting.hear_and_read(&[Talk(90)], &mut events);
    let before = [Talk(10), Quiet(3), Talk(43), Quiet(3)];
    meeting.hear_and_read(&before, &mut events);
    assert_eq!(at_pauses(&events), ["146"]);
    meeting.hear(MIC, &[Quiet(3)]);
    settle();
    meeting.stop(&[MIC]);
    let events = meeting.rest_after(events);
    let finals = finals(&events, MIC);
    assert_eq!((finals.len(), finals[0]), (2, "100"), "{finals:?}");
}

/// Texts of the microphone that are not final.
fn partial_texts(events: &[SpeechEvent]) -> Vec<&str> {
    let text = |event| match event {
        &SpeechEvent::Revised {
            source: MIC,
            ref text,
            is_final: false,
            ..
        } => Some(text.as_str()),
        _ => None,
    };
    events.iter().filter_map(text).collect()
}

#[test]
fn a_finished_sentence_ends_the_segment_while_the_speaker_goes_on() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.say("The budget is too high. And then");
    let events: Vec<_> = meeting.events.try_iter().collect();
    assert_eq!(finals(&events, MIC), ["The budget is too high."]);
    let word = 3 * TENTH as u64;
    let starts = starts(&events, MIC);
    assert_eq!(starts, [0, 5 * word], "{events:?}");
    let settled = events.iter().any(|event| {
        matches!(event, SpeechEvent::Heard { through_frame, .. } if *through_frame == 5 * word)
    });
    assert!(settled, "the core stores only what is settled: {events:?}");
    // The next words are there at once, from the same answer.
    let after = events
        .iter()
        .skip_while(|event| !matches!(event, SpeechEvent::Revised { is_final: true, .. }));
    let after: Vec<_> = after.cloned().collect();
    assert_eq!(partial_texts(&after)[0], "And");
    let asked = meeting.script.asked.load(Ordering::Relaxed) as usize;
    assert_eq!(
        asked,
        partials(&events),
        "the final needs no call of its own"
    );
    meeting.stop(&[MIC]);
    let events = meeting.rest_after(events);
    assert_eq!(
        finals(&events, MIC),
        ["The budget is too high.", "And then"]
    );
}

#[test]
fn sentences_without_a_pause_lose_and_double_no_word() {
    let speech = "I want to go first. Yes. Okay. We have three open points! \
        Did you ask Dr. Smith about version 1.2 of it? He said that it is late. No. \
        The rest of it can wait until the week after that one";
    let mut meeting = Meeting::new(&[MIC]);
    meeting.say(speech);
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    let finals = finals(&events, MIC);
    let words: Vec<_> = speech.split_whitespace().collect();
    assert_eq!(finals.join(" "), words.join(" "));
    assert!(finals.len() >= 5, "{finals:?}");
    assert_whole(&parts(&events), meeting.at[0]);
    assert_eq!(gaps(&events), []);
}

#[test]
fn a_full_stop_that_no_word_follows_ends_nothing() {
    // The engine ends every text with one.
    let mut meeting = Meeting::new(&[MIC]);
    meeting.say("We should move the date.");
    meeting.hear(MIC, &[Quiet(3)]);
    settle();
    let events: Vec<_> = meeting.events.try_iter().collect();
    assert_eq!(finals(&events, MIC), [""; 0], "{events:?}");
    meeting.stop(&[MIC]);
    meeting.rest_after(events);
}

#[test]
fn without_usable_times_only_a_pause_ends_the_segment() {
    for times in [Times::Missing, Times::OneTooMany, Times::Late(60_000)] {
        let mut meeting = Meeting::new(&[MIC]);
        *meeting.script.times.lock().unwrap() = times;
        meeting.say("The budget is too high. And then we wait");
        meeting.stop(&[MIC]);
        let events = meeting.rest();
        let whole = "The budget is too high. And then we wait";
        assert_eq!(finals(&events, MIC), [whole]);
    }
}

#[test]
fn after_a_finished_sentence_a_slow_engine_still_gets_its_pause() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.say("We talk about");
    meeting.script.takes.store(300, Ordering::Relaxed);
    // One answer finishes the sentence. Four times 0.3 s of new audio have to come after it. This is
    // less, and only more with the words that the answer had already.
    meeting.say_at_once("it. And then");
    thread::sleep(500 * MS);
    let asked = meeting.script.asked.load(Ordering::Relaxed);
    meeting.say_at_once("we go on");
    thread::sleep(500 * MS);
    let events: Vec<_> = meeting.events.try_iter().collect();
    assert_eq!(finals(&events, MIC), ["We talk about it."]);
    assert_eq!(meeting.script.asked.load(Ordering::Relaxed), asked);
    meeting.stop(&[MIC]);
    let events = meeting.rest_after(events);
    assert_eq!(
        finals(&events, MIC),
        ["We talk about it.", "And then we go on"]
    );
}

#[test]
fn long_speech_is_cut_at_the_quietest_moment_of_its_last_seconds() {
    for (case, sounds, from, to) in [
        ("a pause", &[Talk(100), Quiet(2), Talk(60)][..], 100, 102),
        ("a softer moment", &[Talk(110), Soft(2), Talk(50)], 110, 112),
        (
            "the second is quieter",
            &[Talk(90), Soft(2), Talk(20), Quiet(2), Talk(50)],
            112,
            114,
        ),
        (
            "the first is quieter",
            &[Talk(90), Quiet(2), Talk(20), Soft(2), Talk(50)],
            90,
            92,
        ),
        (
            "the second is longer",
            &[Talk(90), Quiet(1), Talk(20), Soft(2), Talk(50)],
            111,
            113,
        ),
        (
            "right before the limit",
            &[Talk(110), Soft(2), Talk(36), Quiet(2), Talk(20)],
            148,
            150,
        ),
        (
            "at the start of the last seconds",
            &[Talk(80), Quiet(3), Talk(30), Soft(2), Talk(50)],
            80,
            83,
        ),
        (
            "too long ago",
            &[Talk(75), Quiet(3), Talk(32), Soft(2), Talk(50)],
            110,
            112,
        ),
    ] {
        let meeting = Meeting::all_at_once(sounds);
        meeting.stop(&[MIC]);
        let events = meeting.rest();
        let parts = parts(&events);
        assert_eq!(parts.len(), 2, "{case}: {parts:?}");
        assert_whole(&parts, meeting.at[0]);
        let tenths = |n: usize| (n * TENTH) as u64;
        assert!(
            (tenths(from)..=tenths(to)).contains(&parts[0].1),
            "{case}: {parts:?}"
        );
        assert_eq!(gaps(&events), [], "{case}");
        assert!(completed(&events), "{case}");
    }
}

#[test]
fn five_minutes_without_a_pause_are_cut_and_nothing_is_lost_or_doubled() {
    let mut meeting = Meeting::new(&[MIC]);
    let mut events = Vec::new();
    for _ in 0..60 {
        meeting.hear_and_read(&[Talk(50)], &mut events);
    }
    meeting.stop(&[MIC]);
    let events = meeting.rest_after(events);
    let parts = parts(&events);
    assert_whole(&parts, meeting.at[0]);
    let longest = (LONGEST + DETECTOR_FRAME) as u64;
    let shortest = (LONGEST - CUT_WITHIN) as u64;
    let (_, cut) = parts.split_last().unwrap();
    for (start, end) in cut {
        assert!((shortest..=longest).contains(&(end - start)), "{parts:?}");
    }
    assert_eq!(gaps(&events), []);
    assert!(completed(&events));
}

#[test]
fn each_part_of_long_speech_is_settled_before_the_next_one_opens() {
    // The core stores only what is settled. A part that failed is settled too, after its gap.
    for speechless in [false, true] {
        let mut meeting = Meeting::loading(&[MIC, SYSTEM]);
        set(&meeting.script.speechless, speechless);
        meeting.hear(MIC, &[Talk(390)]);
        meeting.hear(SYSTEM, &[Talk(350)]);
        set(&meeting.script.loads_slowly, false);
        meeting.stop(&[MIC, SYSTEM]);
        let events = meeting.rest();
        for wanted in [MIC, SYSTEM] {
            let (mut settled, mut parts) = (0, 0);
            let mut end = 0;
            for event in &events {
                match *event {
                    SpeechEvent::Opened {
                        source,
                        start_frame,
                        ..
                    } if source == wanted => {
                        assert_eq!((start_frame, settled), (end, end), "{events:?}");
                        parts += 1;
                    }
                    SpeechEvent::Revised {
                        source,
                        end_frame,
                        is_final: true,
                        ..
                    } if source == wanted => end = end_frame,
                    SpeechEvent::Heard {
                        source,
                        through_frame,
                    } if source == wanted => settled = through_frame,
                    SpeechEvent::Gap {
                        source,
                        start_frame,
                        ..
                    } if source == wanted => assert!(start_frame >= settled, "{events:?}"),
                    _ => {}
                }
            }
            assert!(parts >= 3, "{events:?}");
        }
        assert_eq!(gaps(&events).is_empty(), !speechless);
    }
}

#[test]
fn a_pause_that_began_before_the_limit_ends_the_next_segment_on_time() {
    // The first pause is taken for the cut, and the second goes on across the limit.
    let meeting = Meeting::all_at_once(&[Talk(100), Quiet(3), Talk(45), Quiet(20)]);
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    let parts = parts(&events);
    let [_, second] = parts[..] else {
        panic!("{parts:?}");
    };
    // The pause counts from the last frame with speech, not from the cut.
    let last_word = (148 * TENTH).next_multiple_of(DETECTOR_FRAME);
    let end = last_word + FRAMES_TO_END * DETECTOR_FRAME;
    assert_eq!(second.1, end as u64, "{parts:?}");
}

#[test]
fn a_cut_in_the_pause_after_the_last_word_opens_nothing_for_the_silence() {
    let meeting = Meeting::all_at_once(&[Talk(146), Quiet(100), Talk(10), Quiet(10)]);
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    let parts = parts(&events);
    let [first, second] = parts[..] else {
        panic!("{parts:?}");
    };
    let tenths = |n: usize| (n * TENTH) as u64;
    assert!((tenths(146)..tenths(151)).contains(&first.1), "{parts:?}");
    // As for all speech after quiet, 0.3 s come before the words.
    assert!((tenths(242)..tenths(246)).contains(&second.0), "{parts:?}");
}

#[test]
fn a_last_word_between_the_cut_and_the_limit_is_recognized() {
    // It is too short to open a segment by itself.
    let mut meeting = Meeting::all_at_once(&[Talk(147), Quiet(2)]);
    after_loss(&mut meeting, MIC, Duration::ZERO, 0.5, DETECTOR_FRAME);
    let word = meeting.at[0];
    meeting.hear(MIC, &[Quiet(20)]);
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    let parts = parts(&events);
    let [first, second] = parts[..] else {
        panic!("{parts:?}");
    };
    assert_eq!(first.1, second.0, "{parts:?}");
    assert!(
        second.0 < word - DETECTOR_FRAME as u64 && second.1 > word,
        "{parts:?}"
    );
}

#[test]
fn a_sound_that_may_be_speech_does_not_go_on_forever() {
    let meeting = Meeting::all_at_once(&[Talk(10), Murmur(390)]);
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    // The words may go on softly after the first cut, but not after the second. That one drops none
    // of what was heard until then.
    let parts = parts(&events);
    let [first, second] = parts[..] else {
        panic!("{parts:?}");
    };
    assert_eq!(first.1, second.0, "{parts:?}");
    assert!(second.1 - second.0 >= LONGEST as u64, "{parts:?}");
}

#[test]
fn words_after_a_cut_are_shown_again_at_once() {
    let mut meeting = Meeting::new(&[MIC]);
    let mut events = Vec::new();
    meeting.hear_and_read(&[Talk(90)], &mut events);
    // Less new speech after the pause than a partial usually waits for.
    meeting.hear_and_read(&[Talk(56), Quiet(2), Talk(3)], &mut events);
    assert_eq!(starts(&events, MIC).len(), 2, "{events:?}");
    meeting.stop(&[MIC]);
    meeting.rest_after(events);
}

#[test]
fn stop_around_a_cut_keeps_every_word_up_to_the_cutoff() {
    // The limit is reached 15.008 s after the start.
    for after_limit in [0, 1, 128, 129, DETECTOR_FRAME, 5 * TENTH] {
        for quiet in [2, 0] {
            let mut meeting = Meeting::all_at_once(&[Talk(145), Quiet(quiet), Talk(5 - quiet)]);
            assert_eq!(meeting.engine_works(SOON), Some(true));
            // Stop comes while the engine is busy with the cut or right before it.
            set(&meeting.script.hangs, true);
            after_loss(&mut meeting, MIC, Duration::ZERO, 0.5, after_limit);
            meeting.stop(&[MIC]);
            set(&meeting.script.hangs, false);
            let events = meeting.rest();
            let ends: Vec<_> = (events.iter())
                .filter_map(|event| match event {
                    SpeechEvent::Revised {
                        end_frame,
                        is_final: true,
                        ..
                    } => Some(*end_frame),
                    _ => None,
                })
                .collect();
            assert_eq!(ends.last(), Some(&meeting.at[0]), "{after_limit} {quiet}");
            assert_eq!(gaps(&events), []);
            assert!(completed(&events));
        }
    }
}

#[test]
fn a_part_that_fails_costs_no_other_part() {
    // The first part is refused, and the words after the cut are not in its gap.
    let meeting = Meeting::all_at_once(&[Talk(100), Quiet(2), Talk(60)]);
    meeting.script.refuses.store(100, Ordering::Relaxed);
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    let parts = parts(&events);
    assert_eq!(finals(&events, MIC)[0], "");
    assert_eq!(gaps(&events), [(0, parts[0].1, SpeechGap::EngineFailed)]);
    assert_whole(&parts, meeting.at[0]);
}

#[test]
fn a_segment_that_fails_costs_only_itself() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.script.refuses.store(13, Ordering::Relaxed);
    meeting.hear(
        MIC,
        &[Quiet(10), Talk(5), Quiet(10), Talk(10), Quiet(10), Talk(5)],
    );
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    assert_eq!(finals(&events, MIC), ["8", "", "8"]);
    let gaps = gaps(&events);
    let [(start, end, SpeechGap::EngineFailed)] = gaps[..] else {
        panic!("{gaps:?}")
    };
    // Only the speech, to one detector frame, and not the quiet around it.
    assert!(start.abs_diff(25 * TENTH as u64) <= 512, "{gaps:?}");
    assert!(end.abs_diff(35 * TENTH as u64) <= 512, "{gaps:?}");
    assert_eq!(engine_states(&events), [true], "one sentence says little");
    assert!(completed(&events));
}

/// The microphone hears so many whole detector frames in one piece.
fn hear_frames(meeting: &mut Meeting, level: f32, frames: usize) {
    after_loss(meeting, MIC, Duration::ZERO, level, frames * DETECTOR_FRAME);
    settle();
}

/// The detector fails for one frame, also when it is tried again.
fn fail_to_detect(meeting: &mut Meeting) {
    meeting.script.crashes.store(2, Ordering::Relaxed);
    hear_frames(meeting, 0.5, 1);
}

#[test]
fn speech_before_a_failed_detection_is_in_the_gap() {
    let mut meeting = Meeting::new(&[MIC]);
    hear_frames(&mut meeting, 0.0, 50);
    let speech = meeting.at[0];
    // Too few loud frames to open a segment. The last two calls fail in a row.
    for loud in [2, 1, 0] {
        if loud > 0 {
            hear_frames(&mut meeting, 0.5, loud);
        }
        fail_to_detect(&mut meeting);
    }
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    assert_eq!(finals(&events, MIC), [""; 0]);
    let second = speech + 3 * DETECTOR_FRAME as u64;
    let gap = |from, to| (from, to, SpeechGap::EngineFailed);
    assert_eq!(
        gaps(&events),
        [gap(speech, second), gap(second, meeting.at[0])]
    );
}

#[test]
fn a_failed_detection_takes_nothing_from_the_sentence_before() {
    // The sentence is still open, or ended right before the failure or before too few loud frames.
    for (quiet, loud) in [(1, 0), (FRAMES_TO_END, 0), (FRAMES_TO_END, 2)] {
        let mut meeting = Meeting::new(&[MIC]);
        hear_frames(&mut meeting, 0.5, 25);
        hear_frames(&mut meeting, 0.0, quiet);
        let end = meeting.at[0];
        if loud > 0 {
            hear_frames(&mut meeting, 0.5, loud);
        }
        fail_to_detect(&mut meeting);
        meeting.stop(&[MIC]);
        let events = meeting.rest();
        assert_eq!(sentences(&events, MIC), [(0, end)]);
        assert_eq!(
            gaps(&events),
            [(end, meeting.at[0], SpeechGap::EngineFailed)]
        );
    }
}

#[test]
fn an_engine_that_cannot_start_gives_one_gap_and_the_meeting_ends() {
    let (worker, script) = worker();
    set(&script.missing, true);
    let mut meeting = Meeting::begin((worker, script), &[MIC]);
    for _ in 0..10 {
        meeting.hear(MIC, &[Talk(4)]);
        thread::sleep(Duration::from_millis(5));
    }
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    // Whole detector frames. The rest is shorter than any word.
    assert_eq!(gaps(&events), [(0, 125 * 512, SpeechGap::NoEngine)]);
    assert_eq!(finals(&events, MIC), [""; 0]);
    assert_eq!(events[0], SpeechEvent::Engine { works: false });
}

#[test]
fn a_missing_engine_is_reported_before_anyone_speaks_and_again_when_it_works() {
    let (worker, script) = worker_with(CALL_LIMIT, PAUSE);
    set(&script.missing, true);
    let mut meeting = Meeting::begin((worker, script), &[MIC]);
    assert_eq!(meeting.engine_works(SOON), Some(false));
    set(&meeting.script.missing, false);
    let began = Instant::now();
    let mut events = Vec::new();
    let mut heard = 0;
    while engine_states(&events).is_empty() && began.elapsed() < PAUSE + SOON {
        meeting.hear(MIC, &[Quiet(1)]);
        heard += TENTH as u64;
        thread::sleep(Duration::from_millis(100));
        events.extend(meeting.events.try_iter());
    }
    assert!(began.elapsed() > PAUSE * 4 / 5); // a busy Mac only takes longer
    // Every batch asked for the engine. It was tried twice at the start and once after the pause.
    assert_eq!(meeting.script.loads.load(Ordering::Relaxed), 3);
    meeting.hear(MIC, &[Quiet(10), Talk(10), Quiet(10)]);
    meeting.stop(&[MIC]);
    events.extend(meeting.rest());
    assert_eq!(engine_states(&events), [true]);
    let gaps = gaps(&events);
    let [(0, end, SpeechGap::NoEngine)] = gaps[..] else {
        panic!("{gaps:?}")
    };
    // A busy Mac sleeps longer and offers less audio, so only the share is certain.
    assert!(end > heard / 10 * 8, "{gaps:?} of {heard}");
    assert_eq!(finals(&events, MIC), ["13"]);
}

#[test]
fn an_engine_that_keeps_failing_is_reported_once_until_it_works() {
    let mut meeting = Meeting::begin(worker_with(CALL_LIMIT, PAUSE), &[MIC]);
    assert_eq!(meeting.engine_works(SOON), Some(true));
    set(&meeting.script.broken, true);
    for _ in 0..10 {
        meeting.hear(MIC, &[Quiet(1)]);
        thread::sleep(Duration::from_millis(5));
    }
    settle();
    let during: Vec<_> = meeting.events.try_iter().collect();
    assert_eq!(during, [SpeechEvent::Engine { works: false }]);
    // Two calls with two tries each. The other batches started nothing.
    assert_eq!(meeting.script.loads.load(Ordering::Relaxed), 4);
    set(&meeting.script.broken, false);
    thread::sleep(PAUSE);
    meeting.hear(MIC, &[Quiet(10)]);
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    assert_eq!(engine_states(&events), [true]);
    assert!(
        matches!(gaps(&events)[..], [(0, _, SpeechGap::EngineFailed)]),
        "{events:?}"
    );
}

#[test]
fn a_working_detector_does_not_hide_that_nothing_is_recognized() {
    let mut meeting = Meeting::new(&[MIC]);
    assert_eq!(meeting.engine_works(SOON), Some(true));
    set(&meeting.script.speechless, true);
    meeting.hear(MIC, &[Talk(5), Quiet(10), Talk(5), Quiet(10)]);
    assert_eq!(meeting.engine_works(SOON), Some(false));
    meeting.hear(MIC, &[Quiet(10)]);
    settle();
    assert_eq!(
        engine_states(&meeting.events.try_iter().collect::<Vec<_>>()),
        []
    );
    set(&meeting.script.speechless, false);
    meeting.hear(MIC, &[Talk(5), Quiet(10)]);
    assert_eq!(meeting.engine_works(SOON), Some(true));
}

#[test]
fn a_retry_that_only_finds_silence_does_not_end_the_report() {
    let mut meeting = Meeting::begin(worker_with(CALL_LIMIT, PAUSE), &[MIC]);
    assert_eq!(meeting.engine_works(SOON), Some(true));
    set(&meeting.script.dies_of_speech, true);
    meeting.hear(MIC, &[Talk(5), Quiet(10), Talk(5), Quiet(10)]);
    assert_eq!(meeting.engine_works(SOON), Some(false));
    meeting.hear(MIC, &[Quiet(1)]); // finds no engine during the pause
    thread::sleep(PAUSE);
    meeting.hear(MIC, &[Quiet(10)]);
    settle();
    let events: Vec<_> = meeting.events.try_iter().collect();
    let heard = |event: &SpeechEvent| matches!(event, SpeechEvent::Heard { .. });
    assert!(events.iter().any(heard), "it was not tried: {events:?}");
    assert_eq!(engine_states(&events), []);
    set(&meeting.script.dies_of_speech, false);
    meeting.hear(MIC, &[Talk(5), Quiet(10)]);
    assert_eq!(meeting.engine_works(SOON), Some(true));
}

#[test]
fn an_engine_that_only_refuses_is_not_paused() {
    let mut meeting = Meeting::new(&[MIC]);
    assert_eq!(meeting.engine_works(SOON), Some(true));
    set(&meeting.script.speechless, true);
    meeting.hear(MIC, &[Talk(5), Quiet(10), Talk(5), Quiet(10)]);
    assert_eq!(meeting.engine_works(SOON), Some(false));
    settle();
    set(&meeting.script.speechless, false);
    // A pause would keep it from loading again after this crash.
    meeting.script.crashes.store(1, Ordering::Relaxed);
    meeting.hear(MIC, &[Talk(5), Quiet(10)]);
    assert_eq!(meeting.engine_works(SOON), Some(true));
    assert_eq!(meeting.script.loads.load(Ordering::Relaxed), 2);
}

#[test]
fn only_the_oldest_meeting_can_end_a_load() {
    let (worker, script) = worker();
    set(&script.loads_slowly, true);
    let meeting = Meeting::begin((worker, script), &[MIC]);
    settle();
    let next = Generation(2);
    (meeting.worker).begin(next, &[(MIC, RATE)], None, sink().0);
    meeting.worker.stop(next, &[], Duration::ZERO);
    settle();
    set(&meeting.script.loads_slowly, false);
    assert_eq!(meeting.engine_works(SOON), Some(true));
    assert_eq!(meeting.script.loads.load(Ordering::Relaxed), 1);
}

#[test]
fn a_crash_while_loading_loses_nothing() {
    let (worker, script) = worker();
    script.load_crashes.store(1, Ordering::Relaxed);
    let mut meeting = Meeting::begin((worker, script), &[MIC]);
    meeting.hear(MIC, &[Talk(10), Quiet(10)]);
    settle();
    // The same in the middle of a meeting.
    meeting.script.load_crashes.store(1, Ordering::Relaxed);
    meeting.script.crashes.store(1, Ordering::Relaxed);
    meeting.hear(MIC, &[Talk(10), Quiet(10)]);
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    assert_eq!(engine_states(&events), [true]);
    assert_eq!(gaps(&events), []);
    assert_eq!(finals(&events, MIC).len(), 2);
}

#[test]
fn a_stuck_engine_is_reported_while_the_meeting_runs() {
    let mut meeting = Meeting::begin(worker_with(SOON, RETRY_AFTER), &[MIC]);
    assert_eq!(meeting.engine_works(SOON), Some(true));
    set(&meeting.script.hangs, true);
    meeting.hear(MIC, &[Talk(1)]);
    assert_eq!(meeting.engine_works(2 * SOON), Some(false));
}

#[test]
fn a_crash_alone_loses_nothing() {
    let mut meeting = Meeting::new(&[MIC]);
    for _ in 0..3 {
        meeting.script.crashes.store(1, Ordering::Relaxed);
        meeting.hear(MIC, &[Talk(10), Quiet(10)]);
        settle();
    }
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    assert_eq!(gaps(&events), []);
    assert_eq!(finals(&events, MIC).len(), 3);
    assert_eq!(engine_states(&events), [true]);
}

#[test]
fn audio_waits_while_the_engine_loads_and_no_caller_does() {
    let (worker, script) = worker();
    set(&script.loads_slowly, true);
    let mut meeting = Meeting::begin((worker, script), &[MIC, SYSTEM]);
    settle();
    let began = Instant::now();
    meeting.hear(MIC, &[Talk(10), Quiet(290)]);
    meeting.hear(SYSTEM, &[Quiet(450)]);
    assert!(began.elapsed() < SOON, "a caller waited");
    assert_eq!(meeting.events.try_iter().count(), 0);
    set(&meeting.script.loads_slowly, false);
    assert_eq!(meeting.engine_works(SOON), Some(true));
    meeting.stop(&[MIC, SYSTEM]);
    let events = meeting.rest();
    assert_eq!(finals(&events, MIC), ["10"]);
    let second = |s: u64| s * u64::from(RATE);
    assert_eq!(
        gaps(&events),
        [(second(40), second(45), SpeechGap::QueueFull)]
    );
}

#[test]
fn stop_ends_a_load() {
    let (worker, script) = worker();
    set(&script.loads_slowly, true);
    let mut meeting = Meeting::begin((worker, script), &[MIC]);
    meeting.hear(MIC, &[Talk(10)]);
    settle();
    let stop = Instant::now();
    let within = Duration::from_secs(2);
    (meeting.worker).stop(FIRST, &[meeting.cutoff(MIC)], within);
    assert_eq!(meeting.rest(), [SpeechEvent::Ended { complete: false }]);
    assert!(stop.elapsed() < within, "{:?}", stop.elapsed());
}

#[test]
fn prepare_loads_for_the_next_meeting_and_answers_whether_that_worked() {
    let (worker, script) = worker();
    set(&script.missing, true);
    assert_eq!(prepare(&worker).recv_timeout(SOON), Ok(false));
    set(&script.missing, false);
    assert_eq!(prepare(&worker).recv_timeout(SOON), Ok(true), "no pause");
    let meeting = Meeting::begin((worker, script), &[MIC]);
    assert_eq!(meeting.engine_works(SOON), Some(true));
    assert_eq!(meeting.script.loads.load(Ordering::Relaxed), 3);
}

#[test]
fn a_new_meeting_does_not_wait_for_the_pause_after_a_failed_load() {
    let (worker, script) = worker();
    set(&script.missing, true);
    assert_eq!(prepare(&worker).recv_timeout(SOON), Ok(false));
    set(&script.missing, false);
    let meeting = Meeting::begin((worker, script), &[MIC]);
    assert_eq!(meeting.engine_works(SOON), Some(true));
}

/// Runs `action` on the worker's thread right after a load, before the thread looks at its queues.
fn after_a_load(
    worker: &Arc<SpeechWorker>,
    action: impl FnOnce(&SpeechWorker) + Send + 'static,
) -> Receiver<()> {
    let (done, finished) = mpsc::channel();
    let same = Arc::clone(worker);
    worker.prepare(Box::new(move |_| {
        action(&same);
        let _ = done.send(());
    }));
    finished
}

#[test]
fn a_meeting_or_prepare_right_after_release_keeps_the_engine() {
    for meeting in [true, false] {
        let (worker, script) = worker();
        let worker = Arc::new(worker);
        let done = after_a_load(&worker, move |worker| {
            worker.release();
            if meeting {
                worker.begin(FIRST, &[(MIC, RATE)], None, sink().0);
            } else {
                worker.prepare(Box::new(|_| {}));
            }
        });
        assert_eq!(done.recv_timeout(SOON), Ok(()));
        settle();
        assert_eq!(script.released.load(Ordering::Relaxed), 0, "{meeting}");
    }
}

#[test]
fn audio_that_comes_right_after_a_load_still_fits() {
    let (worker, script) = worker();
    set(&script.loads_slowly, true);
    let worker = Arc::new(worker);
    let feed = |worker: &SpeechWorker, tenth: usize| {
        worker.feed(
            FIRST,
            MIC,
            (tenth * TENTH) as u64,
            Duration::ZERO,
            &[0.0; TENTH],
        );
    };
    let done = after_a_load(&worker, move |worker| feed(worker, 200));
    settle();
    let (sink, events) = sink();
    worker.begin(FIRST, &[(MIC, RATE)], None, sink);
    (0..200).for_each(|tenth| feed(&worker, tenth));
    set(&script.loads_slowly, false);
    assert_eq!(done.recv_timeout(SOON), Ok(()));
    let cutoff = Cutoff {
        source: MIC,
        frames: 201 * TENTH as u64,
    };
    worker.stop(FIRST, &[cutoff], SPEECH_DEADLINE);
    let events: Vec<_> = events.iter().collect();
    assert_eq!(gaps(&events), []);
    assert!(completed(&events));
}

#[test]
fn a_load_that_begins_after_stop_ends_in_time_too() {
    let (worker, script) = worker();
    set(&script.missing, true);
    let worker = Arc::new(worker);
    let (sink, events) = sink();
    let within = Duration::from_secs(1);
    let done = after_a_load(&worker, {
        let script = Arc::clone(&script);
        move |worker| {
            worker.begin(FIRST, &[(MIC, RATE)], None, sink);
            worker.stop(FIRST, &[], within);
            set(&script.loads_slowly, true);
        }
    });
    assert_eq!(done.recv_timeout(SOON), Ok(()));
    let end = events.recv_timeout(within);
    assert_eq!(end, Ok(SpeechEvent::Ended { complete: false }));
}

#[test]
fn prepare_loads_again_after_the_end_of_a_session_cut_its_load() {
    let (worker, script) = worker();
    set(&script.loads_slowly, true);
    let answer = prepare(&worker);
    settle();
    let (sink, events) = sink();
    worker.begin(FIRST, &[(MIC, RATE)], None, sink);
    worker.stop(FIRST, &[], Duration::from_millis(600));
    let second = prepare(&worker);
    let end = events.recv_timeout(SOON);
    assert_eq!(end, Ok(SpeechEvent::Ended { complete: false }));
    settle();
    assert!(answer.try_recv().is_err(), "nobody knows yet");
    set(&script.loads_slowly, false);
    assert_eq!(answer.recv_timeout(SOON), Ok(true));
    assert_eq!(second.recv_timeout(SOON), Ok(true));
    settle();
    let released = script.released.load(Ordering::Relaxed);
    assert_eq!(released, 0, "the second one still waits for its meeting");
}

#[test]
fn release_during_a_meeting_also_counts_for_a_prepare_without_an_answer() {
    let (worker, script) = worker();
    set(&script.loads_slowly, true);
    let (sink, events) = sink();
    worker.begin(FIRST, &[(MIC, RATE)], None, sink);
    let answer = prepare(&worker);
    settle();
    worker.release();
    worker.stop(FIRST, &[], Duration::from_millis(600));
    let end = events.recv_timeout(SOON);
    assert_eq!(end, Ok(SpeechEvent::Ended { complete: false }));
    settle();
    let before = script.released.load(Ordering::Relaxed);
    set(&script.loads_slowly, false);
    assert_eq!(answer.recv_timeout(SOON), Ok(true));
    settle();
    let after = script.released.load(Ordering::Relaxed);
    assert_eq!(after, before + 1, "nobody needs the engine");
}

#[test]
fn a_meeting_that_begins_before_the_answer_keeps_the_engine() {
    let (worker, script) = worker();
    set(&script.loads_slowly, true);
    let answer = prepare(&worker);
    settle();
    let mut meeting = Meeting::begin((worker, script), &[MIC]);
    set(&meeting.script.loads_slowly, false);
    assert_eq!(answer.recv_timeout(SOON), Ok(true));
    assert_eq!(meeting.engine_works(SOON), Some(true));
    meeting.hear(MIC, &[Talk(5)]);
    settle();
    assert_eq!(meeting.script.released.load(Ordering::Relaxed), 0);
    assert_eq!(meeting.script.loads.load(Ordering::Relaxed), 1);
}

#[test]
fn the_end_of_the_prepared_meeting_gives_the_memory_back() {
    let (worker, script) = worker();
    assert_eq!(prepare(&worker).recv_timeout(SOON), Ok(true));
    let mut meeting = Meeting::begin((worker, script), &[MIC]);
    meeting.hear(MIC, &[Talk(5)]);
    meeting.stop(&[MIC]);
    assert!(completed(&meeting.rest()));
    assert_eq!(meeting.script.released.load(Ordering::Relaxed), 1);
}

#[test]
fn an_engine_prepared_during_a_meeting_stays_for_the_next_one() {
    let mut meeting = Meeting::new(&[MIC]);
    assert_eq!(prepare(&meeting.worker).recv_timeout(SOON), Ok(true));
    meeting.hear(MIC, &[Talk(5)]);
    meeting.stop(&[MIC]);
    assert!(completed(&meeting.rest()));
    assert_eq!(meeting.script.released.load(Ordering::Relaxed), 0);
    assert_eq!(meeting.script.loads.load(Ordering::Relaxed), 1);
    meeting.worker.release();
    settle();
    assert_eq!(meeting.script.released.load(Ordering::Relaxed), 1);
}

#[test]
fn dropping_the_worker_ends_a_load() {
    let (worker, script) = worker();
    set(&script.loads_slowly, true);
    let answer = prepare(&worker);
    settle();
    drop(worker);
    assert_eq!(answer.recv_timeout(SOON), Ok(false));
}

#[test]
fn preparing_twice_loads_once() {
    let (worker, script) = worker();
    set(&script.loads_slowly, true);
    let first = prepare(&worker);
    settle();
    let second = prepare(&worker);
    set(&script.loads_slowly, false);
    assert_eq!(first.recv_timeout(SOON), Ok(true));
    assert_eq!(second.recv_timeout(SOON), Ok(true));
    assert_eq!(script.loads.load(Ordering::Relaxed), 1);
}

#[test]
fn release_ends_a_load_and_gives_the_memory_back() {
    let (worker, script) = worker();
    set(&script.loads_slowly, true);
    let answer = prepare(&worker);
    settle();
    worker.release();
    assert_eq!(answer.recv_timeout(SOON), Ok(false));
    settle();
    assert_eq!(script.released.load(Ordering::Relaxed), 1);
}

#[test]
fn release_during_a_meeting_changes_nothing() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.hear(MIC, &[Talk(5)]);
    settle();
    meeting.worker.release();
    settle();
    assert_eq!(meeting.script.released.load(Ordering::Relaxed), 0);
    meeting.hear(MIC, &[Talk(5)]);
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    assert_eq!(finals(&events, MIC), ["10"]);
    assert_eq!(meeting.script.loads.load(Ordering::Relaxed), 1);
}

#[test]
fn a_newer_meeting_cannot_hold_up_the_end_of_the_one_before() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.hear(MIC, &[Talk(5)]);
    settle();
    // The last frame never comes, so this one needs all of its time.
    let mut cutoff = meeting.cutoff(MIC);
    cutoff.frames += 1;
    let within = Duration::from_secs(2);
    let stop = Instant::now();
    meeting.worker.stop(FIRST, &[cutoff], within);
    let (sink, second) = sink();
    let next = Generation(2);
    meeting.worker.begin(next, &[(MIC, RATE)], None, sink);
    set(&meeting.script.hangs, true);
    meeting
        .worker
        .feed(next, MIC, 0, Duration::ZERO, &[0.5; 5 * TENTH]);
    assert!(!completed(&meeting.rest()));
    assert!(stop.elapsed() < within, "{:?}", stop.elapsed());
    set(&meeting.script.hangs, false);
    assert_eq!(
        second.recv_timeout(SOON),
        Ok(SpeechEvent::Engine { works: true })
    );
}

#[test]
fn the_source_that_waits_longer_is_heard_first() {
    for (short, long) in [(MIC, SYSTEM), (SYSTEM, MIC)] {
        let mut meeting = Meeting::new(&[MIC, SYSTEM]);
        settle();
        set(&meeting.script.hangs, true);
        meeting.hear(short, &[Quiet(1)]);
        settle(); // the thread now waits for the engine
        meeting.hear(short, &[Quiet(20)]);
        meeting.hear(long, &[Quiet(60)]);
        set(&meeting.script.hangs, false);
        meeting.stop(&[MIC, SYSTEM]);
        let events = meeting.rest();
        let heard = |wanted: Source| {
            events.iter().position(|event| {
                matches!(event, SpeechEvent::Heard { source, through_frame }
                    if *source == wanted && *through_frame > 10 * TENTH as u64)
            })
        };
        assert!(heard(long) < heard(short), "{events:?}");
    }
}

#[test]
fn audio_left_out_right_before_the_cutoff_is_a_gap() {
    let mut meeting = Meeting::new(&[MIC, SYSTEM]);
    settle();
    set(&meeting.script.hangs, true);
    meeting.hear(MIC, &[Quiet(1)]);
    settle();
    meeting.hear(SYSTEM, &[Quiet(130)]);
    set(&meeting.script.hangs, false);
    meeting.stop(&[MIC, SYSTEM]);
    let events = meeting.rest();
    let second = |s: u64| s * u64::from(RATE);
    assert_eq!(
        gaps(&events),
        [(second(10), second(13), SpeechGap::QueueFull)]
    );
    assert!(completed(&events));
}

#[test]
fn a_stuck_engine_ends_at_the_deadline_and_the_text_before_it_stays() {
    // The stuck call is over before the deadline and gets another try.
    let mut meeting = Meeting::begin(worker_with(SOON, RETRY_AFTER), &[MIC, SYSTEM]);
    meeting.hear(MIC, &[Talk(10), Quiet(10)]);
    settle();
    meeting.script.hangs.store(true, Ordering::Relaxed);
    meeting.hear(MIC, &[Talk(10)]);
    settle(); // the call before Stop hangs too
    let stop = Instant::now();
    meeting.stop_within(&[MIC, SYSTEM], PAUSE);
    assert!(stop.elapsed() < Duration::from_millis(50), "Stop waited");
    let events = meeting.rest();
    let took = stop.elapsed();
    assert!(took < PAUSE, "{took:?}");
    assert_eq!(finals(&events, MIC), ["10"]);
    assert!(!completed(&events));
}

#[test]
fn a_switch_waits_less_for_a_stuck_engine() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.script.hangs.store(true, Ordering::Relaxed);
    meeting.hear(MIC, &[Talk(10)]);
    settle(); // a call hangs already, and Stop has to shorten it
    let stop = Instant::now();
    meeting.stop_within(&[MIC], PAUSE);
    let events = meeting.rest();
    assert!(stop.elapsed() < PAUSE, "{:?}", stop.elapsed());
    assert!(!completed(&events));
}

#[test]
fn a_second_stop_can_give_up_at_once_and_never_allows_more_time() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.script.hangs.store(true, Ordering::Relaxed);
    meeting.hear(MIC, &[Talk(10)]);
    meeting.stop(&[MIC]);
    settle();
    let stop = Instant::now();
    let cutoff = [meeting.cutoff(MIC)];
    meeting.worker.stop(FIRST, &cutoff, Duration::ZERO);
    meeting.worker.stop(FIRST, &cutoff, SPEECH_DEADLINE);
    let events = meeting.rest();
    assert!(
        stop.elapsed() < Duration::from_secs(1),
        "{:?}",
        stop.elapsed()
    );
    assert!(!completed(&events));
}

#[test]
fn an_answer_after_the_deadline_is_dropped() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.hear(MIC, &[Talk(10)]);
    settle();
    meeting.script.late.store(true, Ordering::Relaxed);
    meeting.stop_within(&[MIC], PAUSE);
    let events = meeting.rest();
    assert_eq!(finals(&events, MIC), [""; 0]);
    assert!(!completed(&events));
}

#[test]
fn audio_that_never_arrives_ends_at_the_deadline() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.hear(MIC, &[Talk(10), Quiet(10)]);
    let mut cutoff = meeting.cutoff(MIC);
    cutoff.frames += 1;
    meeting.worker.stop(FIRST, &[cutoff], PAUSE);
    let events = meeting.rest();
    assert_eq!(finals(&events, MIC), ["10"]);
    assert!(!completed(&events));
}

#[test]
fn a_full_queue_becomes_a_gap_and_never_blocks_the_caller() {
    let mut meeting = Meeting::new(&[MIC, SYSTEM]);
    settle();
    set(&meeting.script.hangs, true);
    meeting.hear(MIC, &[Talk(1)]);
    settle(); // the thread now waits for the engine
    let began = Instant::now();
    meeting.hear(SYSTEM, &[Quiet(130)]);
    assert!(
        began.elapsed() < Duration::from_secs(1),
        "the caller waited"
    );
    set(&meeting.script.hangs, false);
    settle();
    meeting.hear(SYSTEM, &[Talk(10), Quiet(10)]);
    meeting.stop(&[MIC, SYSTEM]);
    let events = meeting.rest();
    let second = |s: usize| (s * RATE as usize) as u64;
    assert_eq!(
        gaps(&events),
        [(second(10), second(13), SpeechGap::QueueFull)]
    );
    assert_eq!(finals(&events, SYSTEM), ["10"]);
    assert!(completed(&events));
}

#[test]
fn a_jump_in_the_audio_ends_the_segment_and_keeps_the_time() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.hear(MIC, &[Talk(10)]);
    meeting.at[0] += 50 * TENTH as u64;
    meeting.hear(MIC, &[Quiet(10), Talk(10)]);
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    assert_eq!(finals(&events, MIC), ["10", "13"]);
    let starts: Vec<_> = (events.iter())
        .filter_map(|event| match event {
            SpeechEvent::Opened { start_frame, .. } => Some(*start_frame / TENTH as u64),
            _ => None,
        })
        .collect();
    assert_eq!(starts, [0, 66]);
}

/// Feeds audio at this level after a loss. Only accepted frames count, so the number does not jump.
fn after_loss(meeting: &mut Meeting, source: Source, lost: Duration, level: f32, samples: usize) {
    let at = &mut meeting.at[source as usize];
    let samples = vec![level; samples];
    (meeting.worker).feed(FIRST, source, *at, lost, &samples);
    *at += samples.len() as u64;
}

fn starts(events: &[SpeechEvent], wanted: Source) -> Vec<u64> {
    let start = |event: &SpeechEvent| match *event {
        SpeechEvent::Opened {
            source,
            start_frame,
            ..
        } if source == wanted => Some(start_frame),
        _ => None,
    };
    events.iter().filter_map(start).collect()
}

const MS: Duration = Duration::from_millis(1);

#[test]
fn speech_goes_on_across_a_short_loss_and_ends_at_a_longer_one() {
    let just_below = SHORT_LOSS - Duration::from_micros(100);
    for (lost, expected) in [
        (14 * MS, &["20"][..]),
        (just_below, &["20"]),
        (SHORT_LOSS, &["10", "10"]),
        (3000 * MS, &["10", "10"]),
    ] {
        for (source, other) in [(MIC, SYSTEM), (SYSTEM, MIC)] {
            let mut meeting = Meeting::new(&[MIC, SYSTEM]);
            meeting.hear(source, &[Talk(10)]);
            meeting.hear(other, &[Talk(10)]);
            after_loss(&mut meeting, source, lost, 0.5, TENTH);
            meeting.hear(source, &[Talk(9)]);
            meeting.hear(other, &[Talk(10)]);
            meeting.stop(&[MIC, SYSTEM]);
            let events = meeting.rest();
            assert_eq!(finals(&events, source), expected, "{lost:?} {source:?}");
            assert_eq!(finals(&events, other), ["20"], "{lost:?} {source:?}");
            assert_eq!(gaps(&events), [], "capture reports its own gaps");
            // The silence in place of the loss adds no frames.
            let end = events.iter().rev().find_map(|event| match event {
                SpeechEvent::Revised {
                    source: of,
                    end_frame,
                    ..
                } if *of == source => Some(*end_frame),
                _ => None,
            });
            assert_eq!(end, Some(meeting.at[source as usize]));
            assert!(completed(&events));
        }
    }
}

#[test]
fn short_losses_that_add_up_within_a_second_end_the_segment() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.hear(MIC, &[Talk(5)]);
    for _ in 0..4 {
        after_loss(&mut meeting, MIC, 30 * MS, 0.5, 2 * TENTH);
    }
    meeting.stop(&[MIC]);
    // The fourth one is too much. The first part has 1.1 s of audio and 90 ms of silence.
    assert_eq!(finals(&meeting.rest(), MIC), ["11", "2"]);

    let mut meeting = Meeting::new(&[MIC]);
    for _ in 0..10 {
        after_loss(&mut meeting, MIC, 60 * MS, 0.5, 10 * TENTH);
        settle();
    }
    meeting.stop(&[MIC]);
    // One each second is no burst. The first one is before all audio, so nine count.
    assert_eq!(finals(&meeting.rest(), MIC), ["105"]);
}

/// The core says so when a microphone is away, and says how long it was once it is back.
#[test]
fn a_loss_without_audio_ends_the_segment_at_once() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.hear(MIC, &[Talk(10)]);
    after_loss(&mut meeting, MIC, SHORT_LOSS, 0.0, 0);
    let mut events = Vec::new();
    while finals(&events, MIC).is_empty() {
        let limit = Duration::from_secs(30);
        events.push(meeting.events.recv_timeout(limit).expect("a final"));
    }
    assert_eq!(finals(&events, MIC), ["10"]);
    after_loss(&mut meeting, MIC, Duration::from_secs(300), 0.0, 0);
    meeting.hear(MIC, &[Talk(10)]);
    meeting.stop(&[MIC]);
    while !matches!(events.last(), Some(SpeechEvent::Ended { .. })) {
        let limit = SPEECH_DEADLINE + Duration::from_secs(5);
        events.push(meeting.events.recv_timeout(limit).expect("no end"));
    }
    check(&events);
    assert_eq!(finals(&events, MIC), ["10", "10"]);
}

#[test]
fn a_loss_that_ended_a_segment_does_not_count_for_the_next_one() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.hear(MIC, &[Talk(5)]);
    for _ in 0..3 {
        after_loss(&mut meeting, MIC, 60 * MS, 0.5, 3 * TENTH);
    }
    meeting.stop(&[MIC]);
    // The second one ends it.
    assert_eq!(finals(&meeting.rest(), MIC), ["8", "6"]);
}

#[test]
fn a_burst_that_begins_in_quiet_also_ends_the_segment() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.hear(MIC, &[Quiet(10)]);
    after_loss(&mut meeting, MIC, 60 * MS, 0.0, 5 * TENTH);
    // The quiet part is dealt with before the speech and the second loss.
    settle();
    meeting.hear(MIC, &[Talk(4)]);
    after_loss(&mut meeting, MIC, 60 * MS, 0.5, 4 * TENTH);
    meeting.stop(&[MIC]);
    assert_eq!(finals(&meeting.rest(), MIC).len(), 2);
}

#[test]
fn short_losses_before_a_longer_one_move_no_word_after_it() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.hear(MIC, &[Quiet(10)]);
    for _ in 0..5 {
        after_loss(&mut meeting, MIC, 60 * MS, 0.0, 10 * TENTH);
        settle();
    }
    after_loss(&mut meeting, MIC, SHORT_LOSS, 0.0, 10 * TENTH);
    let speech = meeting.at[0];
    meeting.hear(MIC, &[Talk(5)]);
    meeting.stop(&[MIC]);
    let starts = starts(&meeting.rest(), MIC);
    let [start] = starts[..] else {
        panic!("{starts:?}")
    };
    assert!(
        start.abs_diff(speech - 3 * TENTH as u64) <= 512,
        "{start} {speech}"
    );
}

#[test]
fn a_loss_at_the_edge_of_speech_or_of_the_meeting_moves_no_word() {
    let mut meeting = Meeting::new(&[MIC]);
    // Before the first frame it is not part of the audio, as before.
    after_loss(&mut meeting, MIC, 99 * MS, 0.5, TENTH + 16);
    meeting.hear(MIC, &[Talk(9), Quiet(10)]);
    let speech = [meeting.at[0], 0];
    after_loss(&mut meeting, MIC, 14 * MS, 0.5, TENTH);
    meeting.hear(MIC, &[Talk(9)]);
    let speech = [speech[0], meeting.at[0]];
    after_loss(&mut meeting, MIC, 14 * MS, 0.0, TENTH);
    meeting.hear(MIC, &[Quiet(9)]);
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    assert_eq!(finals(&events, MIC), ["10", "13"]);
    let starts = starts(&events, MIC);
    assert_eq!(starts[0], 0);
    assert!(
        starts[1].abs_diff(speech[0] - 3 * TENTH as u64) <= 512,
        "{starts:?}"
    );
    assert!(speech[1] < meeting.at[0]);
    assert_eq!(gaps(&events), []);
}

#[test]
fn an_engine_that_fails_in_the_silence_of_a_loss_adds_no_empty_gap() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.hear(MIC, &[Quiet(16)]);
    settle();
    set(&meeting.script.broken, true);
    after_loss(&mut meeting, MIC, 99 * MS, 0.0, 16);
    settle();
    after_loss(&mut meeting, MIC, SHORT_LOSS, 0.0, TENTH);
    meeting.stop(&[MIC]);
    // `rest` checks that every gap has a length.
    assert!(completed(&meeting.rest()));
}

#[test]
fn words_keep_their_time_through_many_short_losses() {
    use turnlilt_core::transcript::SourceClock;
    let mut meeting = Meeting::new(&[MIC]);
    let mut clock = SourceClock::new(RATE);
    let mut events = Vec::new();
    let (mut now, mut spoken) = (0_i64, Vec::new());
    let ms = 1_000_000;
    // Ten minutes that lose more than four seconds.
    for _ in 0..300 {
        let frame = meeting.at[0];
        clock.gap((frame, now), (frame, now + 14 * ms));
        now += 14 * ms;
        after_loss(&mut meeting, MIC, 14 * MS, 0.0, TENTH);
        meeting.hear(MIC, &[Quiet(14)]);
        spoken.push((meeting.at[0], now + 1500 * ms));
        meeting.hear(MIC, &[Talk(5)]);
        now += 2000 * ms;
        clock.mark(meeting.at[0], now);
        // Stay behind the queue.
        let heard = |event: &SpeechEvent| match *event {
            SpeechEvent::Heard { through_frame, .. } => through_frame,
            SpeechEvent::Revised { end_frame, .. } => end_frame,
            _ => 0,
        };
        while events.iter().rev().take(9).map(heard).max().unwrap_or(0) + 4 * u64::from(RATE)
            < meeting.at[0]
        {
            events.push(meeting.events.recv_timeout(10 * SOON).expect("goes on"));
        }
    }
    meeting.stop(&[MIC]);
    events.extend(
        meeting
            .events
            .iter()
            .take_while(|event| !matches!(event, SpeechEvent::Ended { .. })),
    );
    let starts = starts(&events, MIC);
    assert_eq!(starts.len(), spoken.len());
    for (start, (frame, ns)) in starts.into_iter().zip(spoken) {
        assert!(
            start.abs_diff(frame - 3 * TENTH as u64) <= 512,
            "{start} {frame}"
        );
        let time = clock.start_ns(start);
        assert!((time - (ns - 300 * ms)).abs() <= 32 * ms, "{time} {ns}");
    }
}

#[test]
fn a_lost_input_ends_alone() {
    let mut meeting = Meeting::new(&[MIC, SYSTEM]);
    meeting.hear(MIC, &[Talk(10)]);
    meeting.worker.end_input(FIRST, meeting.cutoff(MIC));
    settle();
    meeting.hear(SYSTEM, &[Talk(10)]);
    meeting.stop(&[MIC, SYSTEM]);
    let events = meeting.rest();
    assert_eq!(finals(&events, MIC), ["10"]);
    assert_eq!(finals(&events, SYSTEM), ["10"]);
    assert!(completed(&events));
}

#[test]
fn frames_count_at_the_rate_of_the_source() {
    let (worker, _script) = worker();
    let (sink, events) = sink();
    worker.begin(FIRST, &[(MIC, 48_000)], None, sink);
    let mut frame = 7_000; // a source need not begin at zero
    for level in [0.0, 0.5, 0.5, 0.0] {
        worker.feed(FIRST, MIC, frame, Duration::ZERO, &[level; 48_000]);
        frame += 48_000;
    }
    worker.stop(
        FIRST,
        &[Cutoff {
            source: MIC,
            frames: frame,
        }],
        SPEECH_DEADLINE,
    );
    let events: Vec<_> = events.iter().take(200).collect();
    check(&events);
    let start = events.iter().find_map(|event| match event {
        SpeechEvent::Opened { start_frame, .. } => Some(*start_frame),
        _ => None,
    });
    // Speech begins after 1 s, and the segment 0.3 s earlier, to one detector frame.
    let expected = 7_000 + 48_000 * 7 / 10;
    assert!(start.unwrap().abs_diff(expected) <= 1536, "{start:?}");
    let heard = events.iter().rev().find_map(|event| match event {
        SpeechEvent::Heard { through_frame, .. } => Some(*through_frame),
        _ => None,
    });
    assert_eq!(heard, Some(frame));
    assert_eq!(finals(&events, MIC), ["23"]);
}

#[test]
fn the_next_meeting_does_not_mix_with_the_one_before() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.hear(MIC, &[Talk(10)]);
    let (sink, second) = sink();
    meeting.stop(&[MIC]);
    let next = Generation(2);
    meeting.worker.begin(next, &[(MIC, RATE)], None, sink);
    meeting
        .worker
        .feed(next, MIC, 0, Duration::ZERO, &[0.5; 5 * TENTH]);
    assert_eq!(finals(&meeting.rest(), MIC), ["10"]);
    // Late frames of the first meeting go nowhere.
    meeting.hear(MIC, &[Talk(10)]);
    let cutoff = Cutoff {
        source: MIC,
        frames: 5 * TENTH as u64,
    };
    meeting.worker.stop(next, &[cutoff], SPEECH_DEADLINE);
    let events: Vec<_> = second.iter().collect();
    check(&events);
    assert_eq!(finals(&events, MIC), ["5"]);
    settle();
    assert!(meeting.script.released.load(Ordering::Relaxed) > 0);
}
