//! Translates one line at a time on one thread. Only the newest line waits for its turn.

use std::io;
use std::mem;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use turnlilt_core::UserText;
use turnlilt_core::caption::{
    LineId, Translate, TranslateSink, TranslationEvent, TranslationRequest, Unavailable,
};
use turnlilt_core::session::{Generation, Source};
use turnlilt_core::transcript::SegmentId;

use crate::prompt;
use crate::{Deadline, Engine, Failure, Limit};

/// Loading maps the model, brings about 3 GB of it into memory and compiles code for the GPU. It
/// took 1 s on a warm M1 Max and 8 to 45 s the first time the helper ran from a new folder. A load
/// that is ended starts from zero the next time, so the limit is far above that.
const LOAD_LIMIT: Duration = Duration::from_secs(300);
/// A line takes about a second. After this long the caption is of no use and the engine stuck.
const CALL_LIMIT: Duration = Duration::from_secs(8);
/// An engine that cannot start or keeps crashing is started again after this time, not for every
/// line.
const RETRY_AFTER: Duration = Duration::from_secs(10);
/// So many failed lines in a row mean that the engine does not work.
const FAILURES: u8 = 2;
/// A longer line is not one that was spoken. Lines of the context are cut to this length.
pub(crate) const LONGEST_LINE: usize = 4000;
/// Translated once after each load, so that the first real line does not wait for the GPU code and
/// the instructions.
const FIRST_LINE: &str = "Hello.";

pub struct CaptionWorker {
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
}

#[derive(Default)]
struct Queue {
    /// Given by the last `prepare` and not taken over yet.
    sink: Option<TranslateSink>,
    /// Lines are taken between `prepare` and `release`.
    prepared: bool,
    prepare: bool,
    release: bool,
    waiting: Option<TranslationRequest>,
    skipped: Vec<LineId>,
    /// Rises with `stop` and `release`. Nothing about a line from before is sent after.
    meeting: u64,
    /// Ends the load or call that runs.
    running: Deadline,
    closing: bool,
}

impl CaptionWorker {
    pub fn new(engine: impl Engine + 'static) -> io::Result<Self> {
        let shared = Arc::new(Shared::default());
        thread::Builder::new()
            .name("turnlilt-caption".into())
            .spawn({
                let shared = Arc::clone(&shared);
                move || run(&shared, engine)
            })?;
        Ok(Self { shared })
    }
}

impl Translate for CaptionWorker {
    fn prepare(&self, sink: TranslateSink) {
        let mut queue = self.shared.lock();
        queue.sink = Some(sink);
        (queue.prepared, queue.prepare, queue.release) = (true, true, false);
        self.shared.wake.notify_one();
    }

    fn release(&self) {
        let mut queue = self.shared.lock();
        (queue.prepared, queue.prepare, queue.release) = (false, false, true);
        queue.sink = None;
        queue.end_meeting();
        queue.running.set(Instant::now());
        self.shared.wake.notify_one();
    }

    fn translate(&self, request: TranslationRequest) {
        let mut queue = self.shared.lock();
        if !queue.prepared {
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
    /// Ends a running call and the thread, but does not wait for them, so that the app can quit.
    fn drop(&mut self) {
        let mut queue = self.shared.lock();
        queue.closing = true;
        queue.running.set(Instant::now());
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

/// The thread's side.
struct Translator<'a, E> {
    engine: E,
    shared: &'a Shared,
    sink: Option<TranslateSink>,
    loaded: bool,
    /// What was said last: `Ok` for ready.
    said: Option<Result<(), Unavailable>>,
    /// Failed lines in a row.
    failures: u8,
    /// Until then the engine is not started again, and the reason why.
    retry: Option<(Instant, Unavailable)>,
}

/// `release` or the drop of the worker ended this, so nothing is said about it.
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
                queue.sink.take(),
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
            if let Ok(loaded) = translator.load() {
                translator.say(loaded);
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

    /// Sends an event about a line unless its meeting stopped meanwhile.
    fn send_about(&self, meeting: u64, event: TranslationEvent) {
        if self.shared.lock().meeting == meeting {
            self.send(event);
        }
    }

    /// Says whether lines can be translated, if that is new.
    fn say(&mut self, state: Result<(), Unavailable>) {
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

    /// The limit of the next load or call, which `release` and drop can end.
    fn limit(&self, within: Duration) -> Result<Limit, Cancelled> {
        let running = Deadline::default();
        let mut queue = self.shared.lock();
        if queue.closing || queue.release {
            return Err(Cancelled);
        }
        queue.running = running.clone();
        Ok(Limit::new(Instant::now() + within, running))
    }

    fn cancelled(&self) -> bool {
        self.shared.lock().running.get().is_some()
    }

    /// Loads the engine if it is not loaded, and translates a first line.
    fn load(&mut self) -> Result<Result<(), Unavailable>, Cancelled> {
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
            text: FIRST_LINE.into(),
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
        // The second try is for a crash while loading.
        if result == Err(Unavailable::NotWorking) && !limit.left().is_zero() {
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
        let Ok(answer) = self.attempt(request, meeting) else {
            return;
        };
        let event = match answer {
            Some(text) => TranslationEvent::Translated { line, text },
            None => TranslationEvent::Failed { line },
        };
        self.send_about(meeting, event);
    }

    /// The caption, or `None` if the engine did not give one. An engine that was lost at once is
    /// loaded again for a second try. A refusal stays, because the answer would be the same.
    fn attempt(
        &mut self,
        request: &TranslationRequest,
        meeting: u64,
    ) -> Result<Option<UserText>, Cancelled> {
        let line = request.line;
        let user = prompt::user(request);
        // The last partial. A second try writes the same words again, which are not sent again.
        let mut shown = String::new();
        let mut tried = false;
        loop {
            if let Err(reason) = self.load()? {
                self.say(Err(reason));
                return Ok(None);
            }
            let limit = self.limit(CALL_LIMIT)?;
            let (shared, sink) = (self.shared, &self.sink);
            let mut show = |answer: &str| {
                let text = prompt::so_far(answer);
                let Some(more) = text.strip_prefix(shown.as_str()) else {
                    return;
                };
                if more.is_empty() {
                    return;
                }
                shown.push_str(more);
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
            if lost && !timed_out && !mem::replace(&mut tried, true) {
                continue;
            }
            // An answer without a caption is like a refusal, but another try would give the same.
            let caption = result.ok().and_then(|answer| {
                let caption = prompt::caption(answer.as_str());
                (!caption.is_empty()).then(|| UserText::from(caption))
            });
            self.failures = match (&caption, timed_out) {
                (Some(_), _) => 0,
                (None, true) => FAILURES,
                (None, false) => self.failures.saturating_add(1),
            };
            if self.failures >= FAILURES {
                if lost && !timed_out {
                    self.retry = Some((Instant::now() + RETRY_AFTER, Unavailable::NotWorking));
                }
                self.say(Err(Unavailable::NotWorking));
            } else if caption.is_some() {
                self.say(Ok(()));
            }
            return Ok(caption);
        }
    }
}
