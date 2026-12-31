use std::io;
use std::mem;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use turnlilt_core::UserText;
use turnlilt_core::caption::{
    LineId, Translate, TranslateSink, TranslationEvent, TranslationRequest, Unavailable,
};
use turnlilt_core::session::{Generation, Source};
use turnlilt_core::transcript::SegmentId;
use turnlilt_helper::WorkerThread;

use crate::prompt;
use crate::{Deadline, Engine, Failure, Limit};

const LOAD_LIMIT: Duration = Duration::from_secs(300);
const SLOWEST_LOAD_SEEN: Duration = Duration::from_secs(45);
const _: () = assert!(
    LOAD_LIMIT.as_secs() > 4 * SLOWEST_LOAD_SEEN.as_secs(),
    "a load that is ended starts from zero the next time"
);
const CALL_LIMIT: Duration = Duration::from_secs(8);
const RETRY_AFTER: Duration = Duration::from_secs(10);
const FAILURES_OF_A_BROKEN_ENGINE: u8 = 2;
pub(crate) const LONGEST_LINE: usize = 4000;
const WARM_UP_LINE: &str = "Hello.";

pub struct CaptionWorker {
    shared: Arc<Shared>,
    _waited_for: WorkerThread,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
}

#[derive(Default)]
struct Queue {
    new_sink: Option<TranslateSink>,
    takes_lines: bool,
    prepare: bool,
    release: bool,
    waiting: Option<TranslationRequest>,
    skipped: Vec<LineId>,
    meeting: u64,
    running_call: Deadline,
    closing: bool,
}

impl CaptionWorker {
    pub fn new(engine: impl Engine + 'static) -> io::Result<Self> {
        let shared = Arc::new(Shared::default());
        let thread = WorkerThread::start("turnlilt-caption", {
            let shared = Arc::clone(&shared);
            move || run(&shared, engine)
        })?;
        Ok(Self {
            shared,
            _waited_for: thread,
        })
    }
}

impl Translate for CaptionWorker {
    fn prepare(&self, sink: TranslateSink) {
        let mut queue = self.shared.lock();
        queue.new_sink = Some(sink);
        (queue.takes_lines, queue.prepare, queue.release) = (true, true, false);
        self.shared.wake.notify_one();
    }

    fn release(&self) {
        let mut queue = self.shared.lock();
        (queue.takes_lines, queue.prepare, queue.release) = (false, false, true);
        queue.new_sink = None;
        queue.end_meeting();
        queue.running_call.set(Instant::now());
        self.shared.wake.notify_one();
    }

    fn translate(&self, request: TranslationRequest) {
        let mut queue = self.shared.lock();
        if !queue.takes_lines {
            return;
        }
        if let Some(older) = queue.waiting.replace(request) {
            queue.skipped.push(older.line);
        }
        self.shared.wake.notify_one();
    }

    fn stop(&self) {
        self.shared.lock().end_meeting();
    }
}

impl Drop for CaptionWorker {
    fn drop(&mut self) {
        let mut queue = self.shared.lock();
        queue.closing = true;
        queue.running_call.set(Instant::now());
        self.shared.wake.notify_one();
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Queue {
    fn end_meeting(&mut self) {
        self.meeting += 1;
        self.waiting = None;
        self.skipped.clear();
    }

    fn has_work(&self) -> bool {
        self.release || self.prepare || self.waiting.is_some() || !self.skipped.is_empty()
    }
}

struct Translator<'a, E> {
    engine: E,
    shared: &'a Shared,
    sink: Option<TranslateSink>,
    loaded: bool,
    said: Option<Result<(), Unavailable>>,
    failures: u8,
    retry: Option<(Instant, Unavailable)>,
}

struct Cancelled;

fn run(shared: &Shared, engine: impl Engine) {
    let mut translator = Translator {
        engine,
        shared,
        sink: None,
        loaded: false,
        said: None,
        failures: 0,
        retry: None,
    };
    loop {
        let (sink, release, prepare, skipped, waiting, meeting) = {
            let mut queue = shared.lock();
            while !queue.closing && !queue.has_work() {
                queue = shared
                    .wake
                    .wait(queue)
                    .unwrap_or_else(PoisonError::into_inner);
            }
            if queue.closing {
                return;
            }
            (
                queue.new_sink.take(),
                mem::take(&mut queue.release),
                mem::take(&mut queue.prepare),
                mem::take(&mut queue.skipped),
                queue.waiting.take(),
                queue.meeting,
            )
        };
        if release {
            translator.release();
            continue;
        }
        if let Some(sink) = sink {
            translator.sink = Some(sink);
            translator.said = None;
        }
        for line in skipped {
            translator.send_about(meeting, TranslationEvent::Skipped { line });
        }
        if prepare {
            translator.retry = None;
            translator.said = None;
            if let Ok(loaded) = translator.load_and_warm_up() {
                translator.say_if_new(loaded);
            }
        }
        if let Some(request) = waiting {
            translator.translate(&request, meeting);
        }
    }
}

impl<E: Engine> Translator<'_, E> {
    fn send(&self, event: TranslationEvent) {
        if let Some(sink) = &self.sink {
            sink(event);
        }
    }

    fn send_about(&self, meeting: u64, event: TranslationEvent) {
        if self.shared.lock().meeting == meeting {
            self.send(event);
        }
    }

    fn say_if_new(&mut self, state: Result<(), Unavailable>) {
        if self.said != Some(state) {
            self.said = Some(state);
            self.send(match state {
                Ok(()) => TranslationEvent::Ready,
                Err(reason) => TranslationEvent::Unavailable(reason),
            });
        }
    }

    fn release(&mut self) {
        self.engine.release();
        self.loaded = false;
        self.sink = None;
        self.said = None;
        self.failures = 0;
        self.retry = None;
    }

    fn limit(&self, within: Duration) -> Result<Limit, Cancelled> {
        let running = Deadline::default();
        let mut queue = self.shared.lock();
        if queue.closing || queue.release {
            return Err(Cancelled);
        }
        queue.running_call = running.clone();
        Ok(Limit::new(Instant::now() + within, running))
    }

    fn cancelled(&self) -> bool {
        self.shared.lock().running_call.get().is_some()
    }

    fn load_and_warm_up(&mut self) -> Result<Result<(), Unavailable>, Cancelled> {
        if self.loaded {
            return Ok(Ok(()));
        }
        if let Some((at, reason)) = self.retry
            && Instant::now() < at
        {
            return Ok(Err(reason));
        }
        let limit = self.limit(LOAD_LIMIT)?;
        let first = prompt::user(&TranslationRequest {
            line: LineId {
                generation: Generation(0),
                source: Source::SystemAudio,
                segment: SegmentId(0),
                sentence: 0,
            },
            text: WARM_UP_LINE.into(),
            context: Vec::new(),
        });
        let load = |engine: &mut E| {
            engine.load(&limit)?;
            match engine.answer(prompt::system(), &first, &limit, &mut |_| {}) {
                Ok(_) => Ok(()),
                Err(_) => {
                    engine.release();
                    Err(Unavailable::NotWorking)
                }
            }
        };
        let mut result = load(&mut self.engine);
        let may_have_crashed = result == Err(Unavailable::NotWorking);
        if may_have_crashed && !limit.left().is_zero() {
            result = load(&mut self.engine);
        }
        if self.cancelled() {
            return Err(Cancelled);
        }
        self.loaded = result.is_ok();
        self.retry = result
            .err()
            .map(|reason| (Instant::now() + RETRY_AFTER, reason));
        Ok(result)
    }

    fn translate(&mut self, request: &TranslationRequest, meeting: u64) {
        let line = request.line;
        let length = request.text.as_str().len();
        let spoken = !request.text.as_str().trim().is_empty() && length <= LONGEST_LINE;
        if !spoken {
            self.send_about(meeting, TranslationEvent::Failed { line });
            return;
        }
        let Ok(answer) = self.caption_with_second_try(request, meeting) else {
            return;
        };
        let event = match answer {
            Some(text) => TranslationEvent::Translated { line, text },
            None => TranslationEvent::Failed { line },
        };
        self.send_about(meeting, event);
    }

    fn caption_with_second_try(
        &mut self,
        request: &TranslationRequest,
        meeting: u64,
    ) -> Result<Option<UserText>, Cancelled> {
        let line = request.line;
        let user = prompt::user(request);
        let mut already_sent = String::new();
        let mut second_try = false;
        loop {
            if let Err(reason) = self.load_and_warm_up()? {
                self.say_if_new(Err(reason));
                return Ok(None);
            }
            let limit = self.limit(CALL_LIMIT)?;
            let (shared, sink) = (self.shared, &self.sink);
            let mut show = |answer: &str| {
                let text = prompt::so_far(answer);
                let Some(more) = text.strip_prefix(already_sent.as_str()) else {
                    return;
                };
                if more.is_empty() {
                    return;
                }
                already_sent.push_str(more);
                let current = shared.lock().meeting == meeting;
                if current && let Some(sink) = sink {
                    let text = text.into();
                    sink(TranslationEvent::Partial { line, text });
                }
            };
            let result = self
                .engine
                .answer(prompt::system(), &user, &limit, &mut show);
            let lost = result == Err(Failure::Lost);
            self.loaded = !lost;
            if self.cancelled() {
                return Err(Cancelled);
            }
            let timed_out = result.is_err() && limit.left().is_zero();
            if lost && !timed_out && !mem::replace(&mut second_try, true) {
                continue;
            }
            let caption = result.ok().and_then(|answer| {
                let caption = prompt::caption(answer.as_str());
                (!caption.is_empty()).then(|| UserText::from(caption))
            });
            self.failures = match (&caption, timed_out) {
                (Some(_), _) => 0,
                (None, true) => FAILURES_OF_A_BROKEN_ENGINE,
                (None, false) => self.failures.saturating_add(1),
            };
            if self.failures >= FAILURES_OF_A_BROKEN_ENGINE {
                if lost && !timed_out {
                    self.retry = Some((Instant::now() + RETRY_AFTER, Unavailable::NotWorking));
                }
                self.say_if_new(Err(Unavailable::NotWorking));
            } else if caption.is_some() {
                self.say_if_new(Ok(()));
            }
            return Ok(caption);
        }
    }
}
