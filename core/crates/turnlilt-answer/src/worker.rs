use std::io;
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use turnlilt_core::answers::{
    AnswerEvent, AnswerId, AnswerProblem, AnswerSink, Answerer, Facts, Question,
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
    waiting: Option<Question>,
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
            state.waiting = Some(question);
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

    fn runs(&self) -> bool {
        self.shared.lock().turn == self.number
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
            let (forget, question, number, end) = {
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
            let Some(question) = question else {
                continue;
            };
            let id = question.id;
            let turn = Turn {
                shared,
                number,
                id,
                end,
            };
            if let Err(problem) = self.ask(&turn, &question) {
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
        let may_send = || turn.say(AnswerEvent::Sending(question.id));
        let facts = facts::find(&claude, project, question, &limit, may_send)?;
        let facts = Arc::new(facts);
        turn.say(AnswerEvent::Found(question.id, Arc::clone(&facts)));
        self.word(turn, &claude, &own, &facts, question)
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
        &self,
        turn: &Turn,
        claude: &Claude,
        own: &Path,
        facts: &Facts,
        question: &Question,
    ) -> Result<(), AnswerProblem> {
        let limit = turn.limit(self.surroundings.wording);
        let empty =
            Folder::create(own, &self.surroundings.home).map_err(|_| AnswerProblem::NotWorking)?;
        let (style, wish) = (question.style, &question.instruction);
        let wording = words::say(claude, &empty, facts, style, wish, &limit, || turn.runs())?;
        drop(empty);
        turn.say(AnswerEvent::Worded(turn.id, wording));
        Ok(())
    }
}
