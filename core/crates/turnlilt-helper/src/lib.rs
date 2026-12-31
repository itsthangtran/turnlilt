//! Starts, limits and ends the helper processes that run the models. What is said to a helper, and
//! when it is started again, is up to the crate that uses it.

use std::convert::Infallible;
use std::io::{self, BufReader};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// How long the app waits at most for each worker when it quits.
pub const LONGEST_QUIT: Duration = Duration::from_secs(1);

const LOOK_FOR_SHORTER_LIMIT: Duration = Duration::from_millis(100);

/// Ends calls before their own time is over. Open until it is set. All clones are the same deadline.
#[derive(Clone, Default)]
pub struct Deadline(Arc<Mutex<Option<Instant>>>);

impl Deadline {
    pub fn get(&self) -> Option<Instant> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sets the deadline, or moves it to an earlier time. Never to a later one.
    pub fn set(&self, at: Instant) {
        let mut deadline = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *deadline = Some(deadline.map_or(at, |known| known.min(at)));
    }
}

/// When a call has to be over. Its deadline can bring this forward while the call runs.
#[derive(Clone)]
pub struct Limit {
    latest: Instant,
    deadline: Deadline,
}

impl Limit {
    pub fn new(latest: Instant, deadline: Deadline) -> Self {
        Self { latest, deadline }
    }

    pub fn left(&self) -> Duration {
        let end = self.deadline.get().unwrap_or(self.latest);
        end.min(self.latest)
            .saturating_duration_since(Instant::now())
    }
}

/// A running helper process. Dropping it kills the process and waits until it is gone.
pub struct Helper {
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    limits: Option<Sender<Option<Limit>>>,
    watchdog: Option<JoinHandle<()>>,
}

impl Helper {
    /// The process gets no variables, because some make a native library write what it is given into
    /// files. What it prints as an error goes nowhere, because that can hold the words of a meeting.
    pub fn start(program: &Path, argument: &Path) -> io::Result<Self> {
        let mut child = Command::new(program)
            .arg(argument)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let input = child.stdin.take().expect("piped above");
        let output = BufReader::new(child.stdout.take().expect("piped above"));
        let process = Process(child);
        let (limits, received) = mpsc::channel();
        let watchdog = thread::Builder::new()
            .name("turnlilt-helper-limit".into())
            .spawn(move || watch(process, &received))?;
        Ok(Self {
            input,
            output,
            limits: Some(limits),
            watchdog: Some(watchdog),
        })
    }

    /// Returns the helper only if the exchange succeeds. An error or the end of the limit ends the
    /// process, which also ends a read or write that waits for it.
    pub fn within<T>(
        mut self,
        limit: &Limit,
        exchange: impl FnOnce(&mut ChildStdin, &mut BufReader<ChildStdout>) -> io::Result<T>,
    ) -> io::Result<(Self, T)> {
        self.set_limit(Some(limit.clone()));
        let answer = exchange(&mut self.input, &mut self.output)?;
        self.set_limit(None);
        Ok((self, answer))
    }

    fn set_limit(&self, limit: Option<Limit>) {
        if let Some(limits) = &self.limits {
            let _ = limits.send(limit);
        }
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.limits = None;
        if let Some(watchdog) = self.watchdog.take() {
            let _ = watchdog.join();
        }
    }
}

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn watch(process: Process, limits: &Receiver<Option<Limit>>) {
    let mut running: Option<Limit> = None;
    loop {
        let received = match &running {
            None => limits.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(limit) => limits.recv_timeout(limit.left().min(LOOK_FOR_SHORTER_LIMIT)),
        };
        match received {
            Ok(limit) => running = limit,
            Err(RecvTimeoutError::Timeout)
                if running
                    .as_ref()
                    .is_some_and(|limit| !limit.left().is_zero()) => {}
            Err(_) => break,
        }
    }
    drop(process);
}

/// The thread that owns the engine of a worker. The app ends right after it drops the worker, so
/// dropping this waits until the engine is dropped too, but at most [`LONGEST_QUIT`]. Tell the thread
/// to end first.
pub struct WorkerThread {
    ended: Mutex<Receiver<Infallible>>,
}

impl WorkerThread {
    /// `work` owns the engine.
    pub fn start(name: &str, work: impl FnOnce() + Send + 'static) -> io::Result<Self> {
        let (running, ended) = mpsc::channel();
        thread::Builder::new().name(name.into()).spawn(move || {
            let _running = running;
            work();
        })?;
        Ok(Self {
            ended: Mutex::new(ended),
        })
    }
}

impl Drop for WorkerThread {
    fn drop(&mut self) {
        let ended = self.ended.get_mut().unwrap_or_else(PoisonError::into_inner);
        let _ = ended.recv_timeout(LONGEST_QUIT);
    }
}
