use std::cell::Cell;
use std::io;
use std::mem;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use turnlilt_core::UserText;
use turnlilt_core::answers::{
    AnswerEvent, AnswerId, AnswerProblem, AnswerSink, Answerer, Facts, Question, Request,
    Rewording, SpeakingStyle,
};
use turnlilt_helper::{Deadline, Limit, WorkerThread};

use crate::claude::Claude;
use crate::copy::copy;
use crate::folder::{Folder, Own, delete_left_behind};
use crate::{Surroundings, facts, words};

/// Asks the installed Claude Code. Dropping it ends the request that runs and deletes the copy of
/// the project, and waits for that at most [`turnlilt_helper::LONGEST_QUIT`].
///
/// An event never comes after the call that ended its request. So its sink must not call the worker.
pub struct AnswerWorker {
    shared: Arc<Shared>,
    _waited_for: WorkerThread,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

#[derive(Default)]
struct State {
    sink: Option<AnswerSink>,
    waiting: Option<Request>,
    forget: bool,
    closing: bool,
    turn: u64,
    running: Deadline,
}

impl AnswerWorker {
    /// `folder` is for the copies of projects. Several apps may share it: each has a folder of its
    /// own in it. This deletes what an app that crashed left there.
    pub fn new(folder: PathBuf, surroundings: Surroundings) -> io::Result<Self> {
        let shared = Arc::new(Shared::default());
        let thread = WorkerThread::start("turnlilt-answer", {
            let shared = Arc::clone(&shared);
            move || {
                delete_left_behind(&folder, &surroundings.home);
                let mut asker = Asker {
                    folder,
                    surroundings,
                    copy: None,
                    own: None,
                };
                asker.run(&shared);
            }
        })?;
        Ok(Self {
            shared,
            _waited_for: thread,
        })
    }
}

impl Answerer for AnswerWorker {
    fn listen(&self, sink: AnswerSink) {
        self.shared.lock().sink = Some(sink);
    }

    fn ask(&self, question: Question) {
        self.shared.change(|state| {
            state.waiting = Some(Request::Ask(question));
        });
    }

    fn reword(&self, rewording: Rewording) {
        self.shared.change(|state| {
            state.waiting = Some(Request::Reword(rewording));
        });
    }

    fn stop(&self) {
        self.shared.change(|_| {});
    }

    fn forget(&self) {
        self.shared.change(|state| state.forget = true);
    }
}

impl Drop for AnswerWorker {
    fn drop(&mut self) {
        self.shared.change(|state| state.closing = true);
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.lock();
        state.turn += 1;
        state.waiting = None;
        state.running.set(Instant::now());
        change(&mut state);
        self.wake.notify_one();
    }
}

struct Turn<'a> {
    shared: &'a Shared,
    number: u64,
    id: AnswerId,
    end: Deadline,
    sent: Cell<bool>,
}

impl Turn<'_> {
    fn say(&self, event: AnswerEvent) -> bool {
        let state = self.shared.lock();
        let runs = state.turn == self.number;
        if runs && let Some(sink) = &state.sink {
            sink(event);
        }
        runs
    }

    fn may_send(&self) -> bool {
        if self.sent.replace(true) {
            return self.shared.lock().turn == self.number;
        }
        self.say(AnswerEvent::Sending(self.id))
    }

    fn limit(&self, time: Duration) -> Limit {
        Limit::new(Instant::now() + time, self.end.clone())
    }
}

struct Asker {
    folder: PathBuf,
    surroundings: Surroundings,
    copy: Option<(PathBuf, Folder)>,
    own: Option<Own>,
}

impl Asker {
    fn run(&mut self, shared: &Shared) {
        loop {
            let (forget, request, number, end) = {
                let mut state = shared.lock();
                while !state.closing && !state.forget && state.waiting.is_none() {
                    let woken = shared.wake.wait(state);
                    state = woken.unwrap_or_else(PoisonError::into_inner);
                }
                if state.closing {
                    return;
                }
                state.running = Deadline::default();
                let forget = mem::take(&mut state.forget);
                let running = state.running.clone();
                (forget, state.waiting.take(), state.turn, running)
            };
            if forget {
                self.copy = None;
            }
            let Some(request) = request else {
                continue;
            };
            let id = match &request {
                Request::Ask(question) => question.id,
                Request::Reword(rewording) => rewording.id,
            };
            let turn = Turn {
                shared,
                number,
                id,
                end,
                sent: Cell::new(false),
            };
            let answered = match request {
                Request::Ask(question) => self.ask(&turn, &question),
                Request::Reword(it) => self.word(&turn, &it.facts, it.style, &it.instruction),
            };
            if let Err(problem) = answered {
                turn.say(AnswerEvent::Failed(id, problem));
            }
        }
    }

    fn ask(&mut self, turn: &Turn, question: &Question) -> Result<(), AnswerProblem> {
        let limit = turn.limit(self.surroundings.finding);
        let own = self.own_folder(&limit)?;
        let claude = Claude::find(&self.surroundings)?;
        let known = self
            .copy
            .take()
            .filter(|(of, project)| *of == question.folder && project.path().is_dir());
        let project = match known {
            Some((_, project)) => project,
            None => copy(&question.folder, &own, &self.surroundings, &limit)?,
        };
        let (_, project) = self.copy.insert((question.folder.clone(), project));
        let facts = facts::find(&claude, project, question, &limit, || turn.may_send())?;
        let facts = Arc::new(facts);
        turn.say(AnswerEvent::Found(question.id, Arc::clone(&facts)));
        self.word(turn, &facts, question.style, &question.instruction)
    }

    fn own_folder(&mut self, limit: &Limit) -> Result<PathBuf, AnswerProblem> {
        if self.own.as_ref().is_none_or(|it| !it.path().is_dir()) {
            self.copy = None;
            self.own = None;
            let made = Own::create(&self.folder, limit);
            self.own = Some(made.map_err(|_| AnswerProblem::NotWorking)?);
        }
        let own = self.own.as_ref().ok_or(AnswerProblem::NotWorking)?;
        Ok(own.path().into())
    }

    fn word(
        &mut self,
        turn: &Turn,
        facts: &Facts,
        style: SpeakingStyle,
        instruction: &UserText,
    ) -> Result<(), AnswerProblem> {
        let limit = turn.limit(self.surroundings.wording);
        let own = self.own_folder(&limit)?;
        let empty =
            Folder::create(&own, &self.surroundings.home).map_err(|_| AnswerProblem::NotWorking)?;
        let claude = Claude::find(&self.surroundings)?;
        let may_send = || turn.may_send();
        let wording = words::say(&claude, &empty, facts, style, instruction, &limit, may_send)?;
        drop(empty);
        turn.say(AnswerEvent::Worded(turn.id, wording));
        Ok(())
    }
}
