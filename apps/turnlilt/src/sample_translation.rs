//! A made-up translator for the sample meeting. It knows the lines that `sample_speech` says and
//! answers after about as long as the real one takes, without a model.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use turnlilt_core::caption::{
    Translate, TranslateSink, TranslationEvent, TranslationRequest, Unavailable,
};

use crate::sample_speech::Outage;

const DELAY: Duration = Duration::from_millis(400);
/// A translation comes in parts of so many words, one after the other.
const PART: usize = 4;
const PART_DELAY: Duration = Duration::from_millis(60);

/// What the call says in `sample_speech`, and its translation.
pub const LINES: [(&str, &str); 3] = [
    (
        "Good morning. Shall we start with the budget?",
        "Chào buổi sáng. Chúng ta bắt đầu với ngân sách nhé?",
    ),
    (
        "The travel line is still too high, so I would like to move part of it into the offsite.",
        "Khoản đi lại vẫn còn quá cao, nên tôi muốn chuyển một phần sang buổi offsite.",
    ),
    (
        "If orders-v2 stays under 250 ms at p95 until Friday, we can expand to 50%, but please do not remove the old version before QA signs off, because the rollback has not been tested yet.",
        "Nếu orders-v2 giữ được dưới 250 ms ở p95 đến thứ Sáu, chúng ta có thể mở rộng lên 50%, nhưng xin đừng gỡ phiên bản cũ trước khi QA duyệt, vì việc rollback vẫn chưa được kiểm thử.",
    ),
];

type Requests = Mutex<Option<Sender<(u64, TranslationRequest)>>>;

pub struct SampleTranslator {
    /// Whether it is out of order. The sample menu changes it.
    outage: Outage,
    requests: Requests,
    /// Counts the calls of `stop` and `release`. A request from before gets no answer.
    epoch: Arc<AtomicU64>,
}

impl SampleTranslator {
    pub fn new(outage: Outage) -> Self {
        Self {
            outage,
            requests: Mutex::default(),
            epoch: Arc::default(),
        }
    }

    fn end_requests(&self) -> u64 {
        self.epoch.fetch_add(1, Ordering::Relaxed)
    }
}

impl Translate for SampleTranslator {
    fn prepare(&self, sink: TranslateSink) {
        let (sender, requests) = mpsc::channel::<(u64, TranslationRequest)>();
        let (outage, epoch) = (self.outage.clone(), Arc::clone(&self.epoch));
        let work = move || {
            let mut works = !outage.is_on();
            sink(availability(works));
            for (asked, request) in requests {
                thread::sleep(DELAY);
                let is_wanted = || asked == epoch.load(Ordering::Relaxed);
                if !is_wanted() {
                    continue;
                }
                if works == outage.is_on() {
                    works = !works;
                    sink(availability(works));
                }
                for event in answer(works, &request) {
                    let is_part = matches!(event, TranslationEvent::Partial { .. });
                    if is_wanted() {
                        sink(event);
                    }
                    if is_part {
                        thread::sleep(PART_DELAY);
                    }
                }
            }
        };
        let started = thread::Builder::new().name("turnlilt-sample-captions".into());
        // Without the thread, nothing is translated and captions go on in English.
        let started = started.spawn(work).is_ok();
        let mut current = self.requests.lock().unwrap_or_else(PoisonError::into_inner);
        *current = started.then_some(sender);
    }

    fn release(&self) {
        self.end_requests();
        *self.requests.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    fn translate(&self, request: TranslationRequest) {
        let requests = self.requests.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(requests) = &*requests {
            let _ = requests.send((self.epoch.load(Ordering::Relaxed), request));
        }
    }

    fn stop(&self) {
        self.end_requests();
    }
}

const fn availability(works: bool) -> TranslationEvent {
    if works {
        TranslationEvent::Ready
    } else {
        TranslationEvent::Unavailable(Unavailable::NotWorking)
    }
}

fn answer(works: bool, request: &TranslationRequest) -> Vec<TranslationEvent> {
    let line = request.line;
    let known = LINES.iter().find(|it| it.0 == request.text.as_str());
    let Some((_, vietnamese)) = known.filter(|_| works) else {
        return vec![TranslationEvent::Failed { line }];
    };
    let spaces = vietnamese.match_indices(' ').map(|(at, _)| at);
    let parts = spaces.skip(PART - 1).step_by(PART);
    let parts = parts.map(|end| TranslationEvent::Partial {
        line,
        text: vietnamese[..end].into(),
    });
    let whole = TranslationEvent::Translated {
        line,
        text: (*vietnamese).into(),
    };
    parts.chain([whole]).collect()
}

#[cfg(test)]
mod tests {
    use turnlilt_core::caption::LineId;
    use turnlilt_core::session::{Generation, Source};
    use turnlilt_core::transcript::SegmentId;

    use super::*;

    #[test]
    fn it_answers_in_order_and_says_when_it_is_out_of_order() {
        let outage = Outage::default();
        let translator = SampleTranslator::new(outage.clone());
        let (heard, events) = mpsc::channel();
        translator.prepare(Box::new(move |event| heard.send(event).unwrap()));
        let next = || events.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(next(), TranslationEvent::Ready);
        let line = LineId {
            generation: Generation(1),
            source: Source::SystemAudio,
            segment: SegmentId(1),
            sentence: 0,
        };
        let ask = || {
            translator.translate(TranslationRequest {
                line,
                text: LINES[0].0.into(),
                context: Vec::new(),
            });
        };
        ask();
        let part = |end: usize| TranslationEvent::Partial {
            line,
            text: LINES[0].1[..end].into(),
        };
        for end in [
            "Chào buổi sáng. Chúng",
            "Chào buổi sáng. Chúng ta bắt đầu với",
        ] {
            assert_eq!(next(), part(end.len()));
        }
        let text = LINES[0].1.into();
        assert_eq!(next(), TranslationEvent::Translated { line, text });
        outage.set(true);
        ask();
        assert_eq!(next(), availability(false));
        assert_eq!(next(), TranslationEvent::Failed { line });
        ask();
        translator.release();
        assert!(events.recv().is_err(), "no answer after the end");
    }
}
