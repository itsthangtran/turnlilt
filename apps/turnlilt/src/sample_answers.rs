//! Made-up answers for the sample meeting. Nothing is read, started or sent. Each question since the
//! consent gets the next of [`Kind`], so that a try can see every state.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use turnlilt_core::answers::{
    AnswerEvent, AnswerId, AnswerProblem, AnswerSink, Answerer, Certainty, Facts, Proof, Question,
    Rewording, SpeakingStyle, Wording,
};

const DELAY: Duration = Duration::from_millis(2500);
const SLOW: Duration = Duration::from_secs(90);
const REWORD_DELAY: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Found,
    NotCertain,
    NotFound,
    Fails,
    Slow,
}

const KINDS: [Kind; 5] = [
    Kind::Found,
    Kind::NotCertain,
    Kind::NotFound,
    Kind::Fails,
    Kind::Slow,
];

struct Lines {
    certainty: Certainty,
    meant: &'static str,
    points: &'static [&'static str],
    proofs: &'static [(&'static str, u32, &'static str)],
    natural: (&'static str, &'static str),
    professional: (&'static str, &'static str),
    casual: (&'static str, &'static str),
}

const RETRIES: Lines = Lines {
    certainty: Certainty::FoundInCode,
    meant: "How many times do we try again?",
    points: &["Two more tries after a timeout, none after another error."],
    proofs: &[
        ("src/notify.ts", 5, "if (error !== 'timeout') throw error;"),
        ("src/config.ts", 2, "export const retries = 2;"),
    ],
    natural: (
        "We try twice more, so three times in total. That’s only for timeouts. Any other error isn’t retried.",
        "Mình thử thêm hai lần, tổng cộng ba lần. Chỉ áp dụng khi bị timeout. Lỗi khác thì không thử lại.",
    ),
    professional: (
        "The system makes two further attempts after a timeout, three in total. Other errors are not retried.",
        "Hệ thống thử thêm hai lần sau khi bị timeout, tổng cộng ba lần. Các lỗi khác không được thử lại.",
    ),
    casual: (
        "Two more tries, so three in all, and only for timeouts. Anything else, we don’t retry.",
        "Thử thêm hai lần nữa, tổng là ba, mà chỉ khi timeout thôi. Lỗi khác thì không thử lại.",
    ),
};

const PHOTOS: Lines = Lines {
    certainty: Certainty::NotCertain,
    meant: "Do the photos get deleted?",
    points: &["A setting says 30 days. Nothing that deletes them was found."],
    proofs: &[("src/config.ts", 5, "export const keepPhotosDays = 30;")],
    natural: (
        "From what I can see, the setting says 30 days, but I didn’t find the part that deletes them.",
        "Theo những gì tôi thấy, cài đặt ghi 30 ngày, nhưng tôi chưa tìm ra phần thực hiện việc xóa.",
    ),
    professional: (
        "The setting specifies 30 days, but I could not find the part that performs the deletion.",
        "Cài đặt quy định 30 ngày, nhưng tôi chưa tìm thấy phần thực hiện việc xóa.",
    ),
    casual: (
        "The setting says 30 days, but I couldn’t spot what actually deletes them.",
        "Cài đặt ghi 30 ngày, nhưng tôi chưa thấy chỗ nào thật sự xóa.",
    ),
};

const CITY: Lines = Lines {
    certainty: Certainty::NotFound,
    meant: "Which city is the database in?",
    points: &[],
    proofs: &[],
    natural: (
        "I don’t have that right now. Let me check and get back to you.",
        "Hiện tôi chưa có thông tin đó. Để tôi kiểm tra rồi báo lại.",
    ),
    professional: (
        "I do not have that information at the moment. I will confirm and follow up.",
        "Hiện tôi chưa có thông tin này. Tôi sẽ xác nhận và phản hồi sau.",
    ),
    casual: (
        "Not sure right now. I’ll look it up and tell you.",
        "Giờ tôi chưa rõ. Để tôi xem lại rồi nói nhé.",
    ),
};

impl Lines {
    fn facts(&self) -> Facts {
        let proof = |&(file, line, quote): &(&str, u32, &str)| Proof {
            file: file.into(),
            line,
            quote: quote.into(),
        };
        Facts {
            meant: self.meant.into(),
            certainty: self.certainty,
            points: self.points.iter().map(|it| (*it).into()).collect(),
            proofs: self.proofs.iter().map(proof).collect(),
        }
    }

    fn wording(&self, style: SpeakingStyle) -> Wording {
        let (english, vietnamese) = match style {
            SpeakingStyle::Natural => self.natural,
            SpeakingStyle::Professional => self.professional,
            SpeakingStyle::Casual => self.casual,
        };
        Wording {
            style,
            english: english.into(),
            vietnamese: vietnamese.into(),
        }
    }
}

type Sink = Arc<Mutex<Option<AnswerSink>>>;

#[derive(Default)]
pub struct SampleAnswerer {
    sink: Sink,
    epoch: Arc<AtomicU64>,
    asked: AtomicU64,
}

impl SampleAnswerer {
    fn end_request(&self) -> u64 {
        self.epoch.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn answer(&self, id: AnswerId, delay: Duration, events: Vec<AnswerEvent>) {
        let asked = self.end_request();
        let (sink, epoch) = (Arc::clone(&self.sink), Arc::clone(&self.epoch));
        let tell = move |event| {
            let sink = sink.lock().unwrap_or_else(PoisonError::into_inner);
            let is_wanted = asked == epoch.load(Ordering::Relaxed);
            if let Some(sink) = sink.as_ref().filter(|_| is_wanted) {
                sink(event);
            }
        };
        let work = move || {
            tell(AnswerEvent::Sending(id));
            thread::sleep(delay);
            events.into_iter().for_each(tell);
        };
        let thread = thread::Builder::new().name("turnlilt-sample-answer".into());
        if thread.spawn(work).is_err() {
            let sink = self.sink.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(sink) = &*sink {
                sink(AnswerEvent::Failed(id, AnswerProblem::NotWorking));
            }
        }
    }
}

impl Answerer for SampleAnswerer {
    fn listen(&self, sink: AnswerSink) {
        *self.sink.lock().unwrap_or_else(PoisonError::into_inner) = Some(sink);
    }

    fn ask(&self, question: Question) {
        let number = self.asked.fetch_add(1, Ordering::Relaxed);
        let kind = KINDS[number as usize % KINDS.len()];
        let (lines, delay) = match kind {
            Kind::Found => (&RETRIES, DELAY),
            Kind::NotCertain => (&PHOTOS, DELAY),
            Kind::NotFound => (&CITY, DELAY),
            Kind::Slow => (&RETRIES, SLOW),
            Kind::Fails => {
                let failed = AnswerEvent::Failed(question.id, AnswerProblem::SignedOut);
                return self.answer(question.id, DELAY, vec![failed]);
            }
        };
        let events = vec![
            AnswerEvent::Found(question.id, Arc::new(lines.facts())),
            AnswerEvent::Worded(question.id, lines.wording(question.style)),
        ];
        self.answer(question.id, delay, events);
    }

    fn reword(&self, rewording: Rewording) {
        let meant = rewording.facts.meant.as_str();
        let known = [&RETRIES, &PHOTOS, &CITY];
        let known = known.into_iter().find(|it| it.meant == meant);
        let event = known.map_or(
            AnswerEvent::Failed(rewording.id, AnswerProblem::NotWorking),
            |it| AnswerEvent::Worded(rewording.id, it.wording(rewording.style)),
        );
        self.answer(rewording.id, REWORD_DELAY, vec![event]);
    }

    fn stop(&self) {
        self.end_request();
    }

    fn forget(&self) {
        self.end_request();
        self.asked.store(0, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn a_question_that_was_stopped_gets_no_answer() {
        let answerer = SampleAnswerer::default();
        let (heard, events) = mpsc::channel();
        answerer.listen(Box::new(move |event| heard.send(event).unwrap()));
        let question = |id| Question {
            id: AnswerId(id),
            folder: "/made-up".into(),
            sentence: "How often?".into(),
            talk: Vec::new(),
            style: SpeakingStyle::Casual,
            instruction: "".into(),
        };
        let next = || events.recv_timeout(Duration::from_secs(20)).unwrap();
        answerer.ask(question(1));
        assert_eq!(next(), AnswerEvent::Sending(AnswerId(1)));
        answerer.stop();
        answerer.ask(question(2));
        assert_eq!(next(), AnswerEvent::Sending(AnswerId(2)));
        let AnswerEvent::Found(AnswerId(2), facts) = next() else {
            panic!("no facts for the second question");
        };
        assert_eq!(facts.certainty, Certainty::NotCertain);
        let wording = PHOTOS.wording(SpeakingStyle::Casual);
        assert_eq!(next(), AnswerEvent::Worded(AnswerId(2), wording));
    }
}
