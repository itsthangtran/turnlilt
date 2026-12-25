//! A thread that waits for the disk. The end of the app waits for it, but not forever.

use std::io;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// A disk that needs longer hangs.
const LONGEST_WAIT: Duration = Duration::from_secs(5);

pub struct Worker {
    thread: JoinHandle<()>,
    /// Closes when the work is over, however it ended.
    ended: Receiver<()>,
}

impl Worker {
    pub fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> io::Result<Self> {
        let (ends, ended) = mpsc::channel();
        let thread = thread::Builder::new().name(name.into()).spawn(move || {
            let _ends: Sender<()> = ends;
            work();
        })?;
        Ok(Self { thread, ended })
    }

    /// Leaves the thread behind if it hangs.
    pub fn finish(self) {
        if self.ended.recv_timeout(LONGEST_WAIT) == Err(RecvTimeoutError::Disconnected) {
            let _ = self.thread.join();
        }
    }
}
