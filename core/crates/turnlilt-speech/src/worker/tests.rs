use std::iter;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use turnlilt_core::speech::SPEECH_DEADLINE;

use super::*;
use crate::Words;

const MIC: Source = Source::Microphone;
const SYSTEM: Source = Source::SystemAudio;
const FIRST: Generation = Generation(1);
const TENTH: usize = RATE as usize / 10;

#[derive(Default)]
struct Script {
    hangs: AtomicBool,
    late: AtomicBool,
    refuses_tenths: AtomicU32,
    next_calls_that_crash: AtomicU32,
    broken: AtomicBool,
    speechless: AtomicBool,
    takes_ms: AtomicU32,
    asked_to_transcribe: AtomicU32,
    dies_of_speech: AtomicBool,
    next_loads_that_crash: AtomicU32,
    missing: AtomicBool,
    loads_slowly: AtomicBool,
    loads: AtomicU32,
    released: AtomicU32,
    said: Mutex<Vec<String>>,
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

const LEVEL_OF_FIRST_WORD: f32 = 0.2;
const LEVEL_BETWEEN_WORDS: f32 = 0.001;

fn level_of_word(index: usize) -> f32 {
    LEVEL_OF_FIRST_WORD + index as f32 * LEVEL_BETWEEN_WORDS
}

fn set(flag: &AtomicBool, value: bool) {
    flag.store(value, Ordering::Relaxed);
}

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
        if count_down(&self.0.next_calls_that_crash) || self.0.broken.load(Ordering::Relaxed) {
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
        !count_down(&self.0.next_loads_that_crash)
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
        let refused = tenths == self.0.refuses_tenths.load(Ordering::Relaxed)
            || self.0.speechless.load(Ordering::Relaxed);
        self.0.asked_to_transcribe.fetch_add(1, Ordering::Release);
        if refused {
            return Err(Failure::Refused);
        }
        thread::sleep(self.0.takes_ms.load(Ordering::Relaxed) * MS);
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

fn hear_words(audio: &[f32], said: &[String]) -> (UserText, Vec<(u32, u32)>) {
    let (mut text, mut times) = (Vec::new(), Vec::new());
    let mut at = 0;
    for part in audio.chunk_by(|a, b| a == b) {
        let from = at;
        at += part.len();
        if part[0] > 0.1 {
            let index = ((part[0] - LEVEL_OF_FIRST_WORD) / LEVEL_BETWEEN_WORDS).round();
            text.push(said[index as usize].as_str());
            times.push(((from / 16) as u32, (at / 16) as u32));
        }
    }
    (text.join(" ").into(), times)
}

fn start_of(frame: u64) -> i64 {
    (frame * 1_000_000_000 / u64::from(RATE)) as i64
}

struct Meeting {
    worker: SpeechWorker,
    script: Arc<Script>,
    events: Receiver<SpeechEvent>,
    at: [u64; 2],
}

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
const PAUSE: Duration = Duration::from_secs(2);

impl Meeting {
    fn new(sources: &[Source]) -> Self {
        Self::begin(worker(), sources)
    }

    fn begin((worker, script): (SpeechWorker, Arc<Script>), sources: &[Source]) -> Self {
        let (sink, events) = sink();
        let inputs: Vec<_> = sources.iter().map(|&source| (source, RATE)).collect();
        let constant_levels_are_no_echo = None;
        worker.begin_with(
            FIRST,
            &inputs,
            Some("vi"),
            sink,
            constant_levels_are_no_echo,
        );
        Self {
            worker,
            script,
            events,
            at: [0; 2],
        }
    }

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

    fn all_at_once(sounds: &[Sound]) -> Self {
        let mut meeting = Self::loading(&[MIC]);
        meeting.hear(MIC, sounds);
        set(&meeting.script.loads_slowly, false);
        meeting
    }

    fn hear_and_read(&mut self, sounds: &[Sound], events: &mut Vec<SpeechEvent>) {
        let samples: Vec<_> = (sounds.iter())
            .flat_map(|sound| {
                let (level, tenths) = sound.level();
                iter::repeat_n(level, tenths * TENTH)
            })
            .collect();
        let at = &mut self.at[0];
        (self.worker).feed(FIRST, MIC, *at, start_of(*at), Duration::ZERO, &samples);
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
                self.worker.feed(
                    FIRST,
                    source,
                    *at,
                    start_of(*at),
                    Duration::ZERO,
                    &[level; TENTH],
                );
                *at += TENTH as u64;
            }
        }
    }

    fn say(&mut self, words: &str) {
        for word in words.split_whitespace() {
            let index = {
                let mut said = self.script.said.lock().unwrap();
                said.push(word.into());
                said.len() - 1
            };
            let samples = [level_of_word(index); 3 * TENTH];
            (self.worker).feed(
                FIRST,
                MIC,
                self.at[0],
                start_of(self.at[0]),
                Duration::ZERO,
                &samples,
            );
            self.at[0] += samples.len() as u64;
            thread::sleep(20 * MS);
        }
        settle();
    }

    fn say_at_once(&mut self, words: &str) {
        const SHORT_PAUSE: &str = "…";
        let mut samples = Vec::new();
        let mut said = self.script.said.lock().unwrap();
        for word in words.split_whitespace() {
            if word == SHORT_PAUSE {
                samples.extend([0.0; 3 * TENTH]);
            } else {
                samples.extend([level_of_word(said.len()); 3 * TENTH]);
                said.push(word.into());
            }
        }
        drop(said);
        (self.worker).feed(
            FIRST,
            MIC,
            self.at[0],
            start_of(self.at[0]),
            Duration::ZERO,
            &samples,
        );
        self.at[0] += samples.len() as u64;
        settle();
    }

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

    fn rest(&self) -> Vec<SpeechEvent> {
        self.rest_after(Vec::new())
    }

    fn rest_after(&self, mut events: Vec<SpeechEvent>) -> Vec<SpeechEvent> {
        while !matches!(events.last(), Some(SpeechEvent::Ended { .. })) {
            let limit = SPEECH_DEADLINE + Duration::from_secs(5);
            events.push(self.events.recv_timeout(limit).expect("no end"));
        }
        assert_rules_of_every_meeting(&events);
        assert!(self.events.recv_timeout(Duration::from_millis(50)).is_err());
        events
    }
}

fn assert_rules_of_every_meeting(events: &[SpeechEvent]) {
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
            "an empty gap: {missing:?}"
        );
        assert!(
            missing.is_sorted_by(|a, b| a.1 <= b.0),
            "audio in two gaps: {missing:?}"
        );
        for (start, end) in sentences(events, source) {
            let apart = |gap: &(u64, u64)| gap.1 <= start || end <= gap.0;
            assert!(
                missing.iter().all(apart),
                "words {start}..{end} in a gap: {missing:?}"
            );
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
    assert_eq!(finals(&events, MIC), ["13", "23"], "with 0.3 s before");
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
    meeting.script.takes_ms.store(300, Ordering::Relaxed);
    let mut events = Vec::new();
    meeting.hear_and_read(&[Talk(10)], &mut events);
    let less_than_four_times_as_long = Talk(11);
    meeting.hear(MIC, &[less_than_four_times_as_long]);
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
    let tries_of_a_failed_call = 2;
    while meeting.script.asked_to_transcribe.load(Ordering::Acquire) < tries_of_a_failed_call {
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

#[test]
fn a_slow_engine_gives_text_less_often_and_keeps_half_of_the_time_for_finals() {
    let seconds = |cost: Duration| audio_between_partials(cost) as f64 / f64::from(RATE);
    for fast in [Duration::ZERO, 60 * MS, 125 * MS] {
        assert_eq!(seconds(fast), 0.5, "{fast:?}");
    }
    for slow in [200 * MS, 600 * MS, 2000 * MS] {
        let sources_that_speak = 2.0;
        let share = sources_that_speak * slow.as_secs_f64() / seconds(slow);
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
    let still_on_their_way = 5 * TENTH as u64 + 100;
    let mut cutoff = meeting.cutoff(MIC);
    cutoff.frames += still_on_their_way;
    meeting.worker.stop(FIRST, &[cutoff], SPEECH_DEADLINE);
    settle();
    meeting.hear(MIC, &[Talk(5)]);
    (meeting.worker).feed(
        FIRST,
        MIC,
        meeting.at[0],
        start_of(meeting.at[0]),
        Duration::ZERO,
        &[0.5; 100],
    );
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

fn assert_every_frame_is_in_one_part(parts: &[(u64, u64)], end: u64) {
    assert_eq!(parts[0].0, 0, "{parts:?}");
    assert!(
        parts.windows(2).all(|two| two[0].1 == two[1].0),
        "{parts:?}"
    );
    assert_eq!(parts[parts.len() - 1].1, end, "{parts:?}");
}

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
    let asked_to_transcribe = meeting.script.asked_to_transcribe.load(Ordering::Relaxed);
    events.extend(meeting.events.try_iter());
    assert_eq!(at_pauses(&events), ["Can we move it?"]);
    assert_eq!(finals(&events, MIC), [""; 0]);
    meeting.hear(MIC, &[Quiet(10)]);
    settle();
    meeting.stop(&[MIC]);
    let events = meeting.rest_after(events);
    assert_eq!(finals(&events, MIC), ["Can we move it?"]);
    assert_eq!(at_pauses(&events).len(), 1, "once per pause: {events:?}");
    assert_eq!(
        meeting.script.asked_to_transcribe.load(Ordering::Relaxed),
        asked_to_transcribe
    );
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
    let less_than_a_partial_waits_for = "go";
    meeting.say(less_than_a_partial_waits_for);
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
        assert!(
            meeting.script.asked_to_transcribe.load(Ordering::Relaxed) > 0,
            "not read"
        );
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
    meeting.hear_and_read(&[Talk(90)], &mut events);
    let before = [Talk(10), Quiet(3), Talk(43), Quiet(3)];
    meeting.hear_and_read(&before, &mut events);
    assert_eq!(at_pauses(&events), ["146"]);
    meeting.hear(MIC, &[Quiet(3)]);
    settle();
    meeting.stop(&[MIC]);
    let events = meeting.rest_after(events);
    let finals = finals(&events, MIC);
    let cut_in_the_first_pause = (2, "100");
    assert_eq!(
        (finals.len(), finals[0]),
        cut_in_the_first_pause,
        "{finals:?}"
    );
}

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
    let after = events
        .iter()
        .skip_while(|event| !matches!(event, SpeechEvent::Revised { is_final: true, .. }));
    let after: Vec<_> = after.cloned().collect();
    assert_eq!(partial_texts(&after)[0], "And", "from the same answer");
    let asked_to_transcribe = meeting.script.asked_to_transcribe.load(Ordering::Relaxed) as usize;
    assert_eq!(
        asked_to_transcribe,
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
    assert_every_frame_is_in_one_part(&parts(&events), meeting.at[0]);
    assert_eq!(gaps(&events), []);
}

#[test]
fn a_full_stop_that_no_word_follows_ends_nothing() {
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
    meeting.script.takes_ms.store(300, Ordering::Relaxed);
    meeting.say_at_once("it. And then");
    thread::sleep(500 * MS);
    let asked_to_transcribe = meeting.script.asked_to_transcribe.load(Ordering::Relaxed);
    let less_than_four_times_as_long = "we go on";
    meeting.say_at_once(less_than_four_times_as_long);
    thread::sleep(500 * MS);
    let events: Vec<_> = meeting.events.try_iter().collect();
    assert_eq!(finals(&events, MIC), ["We talk about it."]);
    assert_eq!(
        meeting.script.asked_to_transcribe.load(Ordering::Relaxed),
        asked_to_transcribe
    );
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
        assert_every_frame_is_in_one_part(&parts, meeting.at[0]);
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
    assert_every_frame_is_in_one_part(&parts, meeting.at[0]);
    let longest = (LONGEST_SEGMENT + DETECTOR_FRAME) as u64;
    let shortest = (LONGEST_SEGMENT - CUT_WITHIN) as u64;
    let (_, cut) = parts.split_last().unwrap();
    for (start, end) in cut {
        assert!((shortest..=longest).contains(&(end - start)), "{parts:?}");
    }
    assert_eq!(gaps(&events), []);
    assert!(completed(&events));
}

#[test]
fn each_part_of_long_speech_is_settled_before_the_next_one_opens() {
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
    let meeting = Meeting::all_at_once(&[Talk(100), Quiet(3), Talk(45), Quiet(20)]);
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    let parts = parts(&events);
    let [_, second] = parts[..] else {
        panic!("{parts:?}");
    };
    let last_speech = (148 * TENTH).next_multiple_of(DETECTOR_FRAME);
    let end = last_speech + FRAMES_TO_END * DETECTOR_FRAME;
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
    let about_300_ms_before_the_words = tenths(242)..tenths(246);
    assert!(
        about_300_ms_before_the_words.contains(&second.0),
        "{parts:?}"
    );
}

#[test]
fn a_last_word_between_the_cut_and_the_limit_is_recognized() {
    let too_short_for_a_segment = DETECTOR_FRAME;
    let mut meeting = Meeting::all_at_once(&[Talk(147), Quiet(2)]);
    after_loss(
        &mut meeting,
        MIC,
        Duration::ZERO,
        0.5,
        too_short_for_a_segment,
    );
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
    let parts = parts(&events);
    let [first, second] = parts[..] else {
        panic!("only the first cut may open another segment: {parts:?}");
    };
    assert_eq!(first.1, second.0, "{parts:?}");
    assert!(
        second.1 - second.0 >= LONGEST_SEGMENT as u64,
        "the second cut drops nothing: {parts:?}"
    );
}

#[test]
fn words_after_a_cut_are_shown_again_at_once() {
    let mut meeting = Meeting::new(&[MIC]);
    let mut events = Vec::new();
    meeting.hear_and_read(&[Talk(90)], &mut events);
    let less_than_a_partial_waits_for = Talk(3);
    let across_the_limit = [Talk(56), Quiet(2), less_than_a_partial_waits_for];
    meeting.hear_and_read(&across_the_limit, &mut events);
    assert_eq!(starts(&events, MIC).len(), 2, "{events:?}");
    meeting.stop(&[MIC]);
    meeting.rest_after(events);
}

#[test]
fn stop_around_a_cut_keeps_every_word_up_to_the_cutoff() {
    let limit = LONGEST_SEGMENT.next_multiple_of(DETECTOR_FRAME);
    let to_the_limit = limit - 150 * TENTH;
    let around_the_limit = [
        0,
        1,
        to_the_limit,
        to_the_limit + 1,
        DETECTOR_FRAME,
        5 * TENTH,
    ];
    for more in around_the_limit {
        for quiet in [2, 0] {
            let mut meeting = Meeting::all_at_once(&[Talk(145), Quiet(quiet), Talk(5 - quiet)]);
            assert_eq!(meeting.engine_works(SOON), Some(true));
            set(&meeting.script.hangs, true);
            after_loss(&mut meeting, MIC, Duration::ZERO, 0.5, more);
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
            assert_eq!(ends.last(), Some(&meeting.at[0]), "{more} {quiet}");
            assert_eq!(gaps(&events), []);
            assert!(completed(&events));
        }
    }
}

#[test]
fn a_part_that_fails_costs_no_other_part() {
    let meeting = Meeting::all_at_once(&[Talk(100), Quiet(2), Talk(60)]);
    let first_part = 100;
    meeting
        .script
        .refuses_tenths
        .store(first_part, Ordering::Relaxed);
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    let parts = parts(&events);
    assert_eq!(finals(&events, MIC)[0], "");
    assert_eq!(gaps(&events), [(0, parts[0].1, SpeechGap::EngineFailed)]);
    assert_every_frame_is_in_one_part(&parts, meeting.at[0]);
}

#[test]
fn a_segment_that_fails_costs_only_itself() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.script.refuses_tenths.store(13, Ordering::Relaxed);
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
    let (speech_start, speech_end) = (25 * TENTH as u64, 35 * TENTH as u64);
    assert!(start.abs_diff(speech_start) <= 512, "{gaps:?}");
    assert!(end.abs_diff(speech_end) <= 512, "{gaps:?}");
    assert_eq!(engine_states(&events), [true], "one sentence says little");
    assert!(completed(&events));
}

fn hear_frames(meeting: &mut Meeting, level: f32, frames: usize) {
    after_loss(meeting, MIC, Duration::ZERO, level, frames * DETECTOR_FRAME);
    settle();
}

fn fail_to_detect(meeting: &mut Meeting) {
    let both_tries = 2;
    meeting
        .script
        .next_calls_that_crash
        .store(both_tries, Ordering::Relaxed);
    hear_frames(meeting, 0.5, 1);
}

#[test]
fn speech_before_a_failed_detection_is_in_the_gap() {
    let mut meeting = Meeting::new(&[MIC]);
    hear_frames(&mut meeting, 0.0, 50);
    let speech = meeting.at[0];
    let too_few_for_a_segment = [2, 1, 0];
    for loud in too_few_for_a_segment {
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
    let still_open = (1, 0);
    let just_ended = (FRAMES_TO_END, 0);
    let ended_before_too_few_loud_frames = (FRAMES_TO_END, 2);
    for (quiet, loud) in [still_open, just_ended, ended_before_too_few_loud_frames] {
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
    let whole_detector_frames = 125 * 512;
    assert_eq!(
        gaps(&events),
        [(0, whole_detector_frames, SpeechGap::NoEngine)]
    );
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
    assert!(began.elapsed() > PAUSE * 4 / 5);
    let loads = meeting.script.loads.load(Ordering::Relaxed);
    assert_eq!(loads, 3, "two at the start and one after the pause");
    meeting.hear(MIC, &[Quiet(10), Talk(10), Quiet(10)]);
    meeting.stop(&[MIC]);
    events.extend(meeting.rest());
    assert_eq!(engine_states(&events), [true]);
    let gaps = gaps(&events);
    let [(0, end, SpeechGap::NoEngine)] = gaps[..] else {
        panic!("{gaps:?}")
    };
    let most_of_it = heard / 10 * 8;
    assert!(end > most_of_it, "{gaps:?} of {heard}");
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
    let loads = meeting.script.loads.load(Ordering::Relaxed);
    assert_eq!(loads, 4, "two calls with two tries each");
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
    meeting.hear(MIC, &[Quiet(1)]);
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
    meeting
        .script
        .next_calls_that_crash
        .store(1, Ordering::Relaxed);
    meeting.hear(MIC, &[Talk(5), Quiet(10)]);
    let loaded_at_once = meeting.engine_works(SOON);
    assert_eq!(loaded_at_once, Some(true));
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
fn a_crash_while_loading_loses_nothing_before_or_in_a_meeting() {
    let (worker, script) = worker();
    script.next_loads_that_crash.store(1, Ordering::Relaxed);
    let mut meeting = Meeting::begin((worker, script), &[MIC]);
    meeting.hear(MIC, &[Talk(10), Quiet(10)]);
    settle();
    meeting
        .script
        .next_loads_that_crash
        .store(1, Ordering::Relaxed);
    meeting
        .script
        .next_calls_that_crash
        .store(1, Ordering::Relaxed);
    meeting.hear(MIC, &[Talk(10), Quiet(10)]);
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    assert_eq!(engine_states(&events), [true]);
    assert_eq!(gaps(&events), []);
    assert_eq!(finals(&events, MIC).len(), 2);
}

#[test]
fn two_meetings_that_overlap_share_no_detector() {
    let mut detectors: Vec<_> = [FIRST, Generation(2)]
        .into_iter()
        .flat_map(|meeting| [MIC, SYSTEM].map(|source| detector_of_its_own(meeting, source)))
        .collect();
    detectors.sort_unstable();
    detectors.dedup();
    assert_eq!(detectors.len(), 4);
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
        meeting
            .script
            .next_calls_that_crash
            .store(1, Ordering::Relaxed);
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

fn on_the_thread_right_after_a_load(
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
        let done = on_the_thread_right_after_a_load(&worker, move |worker| {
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
            start_of((tenth * TENTH) as u64),
            Duration::ZERO,
            &[0.0; TENTH],
        );
    };
    let done = on_the_thread_right_after_a_load(&worker, move |worker| feed(worker, 200));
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
    let done = on_the_thread_right_after_a_load(&worker, {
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
fn dropping_the_worker_ends_a_call_and_the_engine() {
    let mut meeting = Meeting::new(&[MIC]);
    set(&meeting.script.hangs, true);
    meeting.hear(MIC, &[Talk(5)]);
    settle();
    let began = Instant::now();
    drop(meeting.worker);
    assert!(began.elapsed() < SOON, "{:?}", began.elapsed());
    assert_eq!(Arc::strong_count(&meeting.script), 1, "the engine is left");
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
    let never_comes = 1;
    let mut cutoff = meeting.cutoff(MIC);
    cutoff.frames += never_comes;
    let within = Duration::from_secs(2);
    let stop = Instant::now();
    meeting.worker.stop(FIRST, &[cutoff], within);
    let (sink, second) = sink();
    let next = Generation(2);
    meeting.worker.begin(next, &[(MIC, RATE)], None, sink);
    set(&meeting.script.hangs, true);
    meeting
        .worker
        .feed(next, MIC, 0, 0, Duration::ZERO, &[0.5; 5 * TENTH]);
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
        settle();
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
    let call_limit_before_the_deadline = SOON;
    let worker = worker_with(call_limit_before_the_deadline, RETRY_AFTER);
    let mut meeting = Meeting::begin(worker, &[MIC, SYSTEM]);
    meeting.hear(MIC, &[Talk(10), Quiet(10)]);
    settle();
    meeting.script.hangs.store(true, Ordering::Relaxed);
    meeting.hear(MIC, &[Talk(10)]);
    settle();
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
    settle();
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
    settle();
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

fn after_loss(meeting: &mut Meeting, source: Source, lost: Duration, level: f32, samples: usize) {
    let at = &mut meeting.at[source as usize];
    let samples = vec![level; samples];
    (meeting.worker).feed(FIRST, source, *at, start_of(*at), lost, &samples);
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
            let end = events.iter().rev().find_map(|event| match event {
                SpeechEvent::Revised {
                    source: of,
                    end_frame,
                    ..
                } if *of == source => Some(*end_frame),
                _ => None,
            });
            let accepted = meeting.at[source as usize];
            assert_eq!(end, Some(accepted), "silence for a loss adds no frames");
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
    let events = meeting.rest();
    assert_eq!(finals(&events, MIC), ["11", "2"], "the fourth is too much");

    let mut meeting = Meeting::new(&[MIC]);
    for _ in 0..10 {
        after_loss(&mut meeting, MIC, 60 * MS, 0.5, 10 * TENTH);
        settle();
    }
    meeting.stop(&[MIC]);
    let events = meeting.rest();
    assert_eq!(finals(&events, MIC), ["105"], "one each second is no burst");
}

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
    assert_rules_of_every_meeting(&events);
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
    let events = meeting.rest();
    assert_eq!(finals(&events, MIC), ["8", "6"], "the second one ends it");
}

#[test]
fn a_burst_that_begins_in_quiet_also_ends_the_segment() {
    let mut meeting = Meeting::new(&[MIC]);
    meeting.hear(MIC, &[Quiet(10)]);
    after_loss(&mut meeting, MIC, 60 * MS, 0.0, 5 * TENTH);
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
    let before_the_first_frame = 99 * MS;
    after_loss(&mut meeting, MIC, before_the_first_frame, 0.5, TENTH + 16);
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
    let losses_in_ten_minutes = 300;
    for _ in 0..losses_in_ten_minutes {
        let frame = meeting.at[0];
        clock.gap((frame, now), (frame, now + 14 * ms));
        now += 14 * ms;
        after_loss(&mut meeting, MIC, 14 * MS, 0.0, TENTH);
        meeting.hear(MIC, &[Quiet(14)]);
        spoken.push((meeting.at[0], now + 1500 * ms));
        meeting.hear(MIC, &[Talk(5)]);
        now += 2000 * ms;
        clock.mark(meeting.at[0], now);
        let room_in_the_queue = 4 * u64::from(RATE);
        let heard = |event: &SpeechEvent| match *event {
            SpeechEvent::Heard { through_frame, .. } => through_frame,
            SpeechEvent::Revised { end_frame, .. } => end_frame,
            _ => 0,
        };
        while events.iter().rev().take(9).map(heard).max().unwrap_or(0) + room_in_the_queue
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
    let not_zero = 7_000;
    let mut frame = not_zero;
    for level in [0.0, 0.5, 0.5, 0.0] {
        worker.feed(
            FIRST,
            MIC,
            frame,
            start_of(frame),
            Duration::ZERO,
            &[level; 48_000],
        );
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
    assert_rules_of_every_meeting(&events);
    let start = events.iter().find_map(|event| match event {
        SpeechEvent::Opened { start_frame, .. } => Some(*start_frame),
        _ => None,
    });
    let speech = not_zero + 48_000;
    let expected = speech - 48_000 * 3 / 10;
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
        .feed(next, MIC, 0, 0, Duration::ZERO, &[0.5; 5 * TENTH]);
    assert_eq!(finals(&meeting.rest(), MIC), ["10"]);
    let late_for_the_first_meeting = [Talk(10)];
    meeting.hear(MIC, &late_for_the_first_meeting);
    let cutoff = Cutoff {
        source: MIC,
        frames: 5 * TENTH as u64,
    };
    meeting.worker.stop(next, &[cutoff], SPEECH_DEADLINE);
    let events: Vec<_> = second.iter().collect();
    assert_rules_of_every_meeting(&events);
    assert_eq!(finals(&events, MIC), ["5"]);
    settle();
    assert!(meeting.script.released.load(Ordering::Relaxed) > 0);
}

#[test]
fn what_the_others_say_over_loudspeakers_is_not_said_by_the_user() {
    for loads_slowly in [false, true] {
        let (events, learned) = play_over_loudspeakers(loads_slowly);
        assert!(!starts(&events, SYSTEM).is_empty());
        let said_last = (events.iter())
            .filter_map(|event| match event {
                SpeechEvent::Revised {
                    source: MIC,
                    end_frame,
                    ..
                } => Some(*end_frame),
                _ => None,
            })
            .max();
        assert!(said_last.is_none_or(|end| end < learned), "{said_last:?}");
    }
}

fn play_over_loudspeakers(loads_slowly: bool) -> (Vec<SpeechEvent>, u64) {
    const LEARNED: usize = 50;
    let (worker, script) = worker();
    set(&script.loads_slowly, loads_slowly);
    let (sink, events) = sink();
    worker.begin(FIRST, &[(MIC, RATE), (SYSTEM, RATE)], None, sink);
    let mut meeting = Meeting {
        worker,
        script,
        events,
        at: [0; 2],
    };
    let mut state = 1_u32;
    let played: Vec<f32> = (0..120 * TENTH)
        .map(|i| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let syllable = (i as f32 * std::f32::consts::TAU * 4.0 / RATE as f32).sin();
            ((state >> 16) as f32 / 65_536.0 - 0.5) * syllable.max(0.0)
        })
        .collect();
    let late = TENTH / 2;
    let mic: Vec<f32> = iter::repeat_n(0.0, late)
        .chain(played.iter().copied())
        .collect();
    let the_microphone_opens_first = 1;
    for (tenth, batch) in played.chunks(TENTH).enumerate() {
        let heard_at = start_of((tenth * TENTH) as u64);
        let mic = &mic[tenth * TENTH..][..TENTH];
        for (source, samples) in [(MIC, mic), (SYSTEM, batch)] {
            if source == SYSTEM && tenth < the_microphone_opens_first {
                continue;
            }
            let at = &mut meeting.at[source as usize];
            (meeting.worker).feed(FIRST, source, *at, heard_at, Duration::ZERO, samples);
            *at += TENTH as u64;
        }
        thread::sleep(2 * MS);
    }
    set(&meeting.script.loads_slowly, false);
    settle();
    meeting.stop(&[MIC, SYSTEM]);
    (meeting.rest(), (LEARNED * TENTH) as u64)
}

#[test]
fn a_microphone_that_waits_for_the_sound_of_the_mac_keeps_every_position() {
    let sentences = |echo: Option<EchoCanceller>| {
        let mut meeting = with_echo(echo);
        meeting.feed_both(&[(0.0, 12), (0.5, 13), (0.0, 12), (0.5, 7), (0.0, 1)], 0.0);
        meeting.stop(&[MIC, SYSTEM]);
        let events = meeting.rest();
        let heard = events.iter().rev().find_map(|event| match *event {
            SpeechEvent::Heard {
                source: MIC,
                through_frame,
            } => Some(through_frame),
            _ => None,
        });
        let ends: Vec<_> = (events.iter())
            .filter_map(|event| match *event {
                SpeechEvent::Revised {
                    source: MIC,
                    end_frame,
                    is_final: true,
                    ..
                } => Some(end_frame),
                _ => None,
            })
            .collect();
        assert_eq!(heard, Some(meeting.at[0]));
        ends
    };
    let without = sentences(None);
    assert_eq!(without.len(), 2);
    assert_eq!(sentences(Some(EchoCanceller::new())), without);
}

#[test]
fn sound_of_the_mac_after_its_cutoff_is_not_heard() {
    let mut meeting = with_echo(Some(EchoCanceller::new()));
    meeting.feed_both(&[(0.0, 10)], 0.0);
    settle();
    let microphone_ends_later = Cutoff {
        source: MIC,
        frames: meeting.at[0] + 30 * TENTH as u64,
    };
    let cutoffs = [meeting.cutoff(SYSTEM), microphone_ends_later];
    meeting.worker.stop(FIRST, &cutoffs, SPEECH_DEADLINE);
    settle();
    meeting.feed_both(&[(0.0, 30)], 0.5);
    assert!(starts(&meeting.rest(), SYSTEM).is_empty());
}

fn with_echo(echo: Option<EchoCanceller>) -> Meeting {
    let (worker, script) = worker();
    let (sink, events) = sink();
    worker.begin_with(FIRST, &[(MIC, RATE), (SYSTEM, RATE)], None, sink, echo);
    Meeting {
        worker,
        script,
        events,
        at: [0; 2],
    }
}

impl Meeting {
    fn feed_both(&mut self, mic: &[(f32, usize)], system: f32) {
        let levels = mic
            .iter()
            .flat_map(|&(level, tenths)| iter::repeat_n(level, tenths));
        for mic in levels {
            for (source, level) in [(SYSTEM, system), (MIC, mic)] {
                let at = &mut self.at[source as usize];
                let samples = [level; TENTH];
                (self.worker).feed(FIRST, source, *at, start_of(*at), Duration::ZERO, &samples);
                *at += TENTH as u64;
            }
            thread::sleep(2 * MS);
        }
    }
}
