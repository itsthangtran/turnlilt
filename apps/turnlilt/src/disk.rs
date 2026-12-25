//! Reads and writes the store one job at a time, off the main thread, because a job waits for the
//! disk.

use std::io;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};

use turnlilt_core::notes::Note;
use turnlilt_core::session::NoteId;
use turnlilt_core::{Core, CoreError, KeepAudio, Preferences, Shortcut};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    HideShortcut(Option<Shortcut>),
    KeepAudio(KeepAudio),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job {
    Save(Change),
    Open(NoteId),
    OpenNewest,
}

#[derive(Debug)]
pub enum Answer {
    Saved(Change, Result<Preferences, CoreError>),
    /// `None` when there is no note yet.
    Opened(Result<Option<Note>, CoreError>),
}

/// Dropping it waits for the jobs that were already accepted, so that a choice made just before
/// Quit is saved.
pub struct Disk {
    jobs: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

impl Disk {
    /// `done` runs on the thread of the disk, once for every job and in the same order.
    pub fn start(core: Arc<Core>, done: impl Fn(Answer) + Send + 'static) -> io::Result<Self> {
        let (jobs, accepted) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("turnlilt-disk".into())
            .spawn(move || {
                for (number, job) in accepted.iter().enumerate() {
                    done(run(&core, job, &format!("app-{number}")));
                }
            })?;
        Ok(Self {
            jobs: Some(jobs),
            thread: Some(thread),
        })
    }

    pub fn submit(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            // The thread takes jobs until this sender is dropped.
            let _ = jobs.send(job);
        }
    }
}

fn run(core: &Core, job: Job, request: &str) -> Answer {
    match job {
        Job::Save(change) => {
            let result = match change {
                Change::HideShortcut(shortcut) => core.set_hide_shortcut(request, shortcut),
                Change::KeepAudio(keep_audio) => core.set_keep_audio(request, keep_audio),
            };
            Answer::Saved(change, result)
        }
        Job::Open(note) => Answer::Opened(core.note(&note).map(Some)),
        Job::OpenNewest => Answer::Opened(core.notes().and_then(|notes| {
            let newest = notes.first();
            newest.map(|note| core.note(&note.id)).transpose()
        })),
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
