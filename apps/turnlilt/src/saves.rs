//! Changes the preferences one at a time, off the main thread, because a write waits for the disk.

use std::io;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};

use turnlilt_core::{Core, CoreError, KeepAudio, Preferences, Shortcut};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    HideShortcut(Option<Shortcut>),
    KeepAudio(KeepAudio),
}

/// Dropping it waits for the changes that were already accepted, so that a choice made just before
/// Quit is saved.
pub struct Saves {
    changes: Option<Sender<Change>>,
    thread: Option<JoinHandle<()>>,
}

impl Saves {
    /// `done` runs on the saving thread, once for every change and in the same order.
    pub fn start(
        core: Arc<Core>,
        done: impl Fn(Change, Result<Preferences, CoreError>) + Send + 'static,
    ) -> io::Result<Self> {
        let (changes, accepted) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("turnlilt-saves".into())
            .spawn(move || {
                for (number, change) in accepted.iter().enumerate() {
                    let request = format!("app-{number}");
                    let result = match change {
                        Change::HideShortcut(shortcut) => {
                            core.set_hide_shortcut(&request, shortcut)
                        }
                        Change::KeepAudio(keep_audio) => core.set_keep_audio(&request, keep_audio),
                    };
                    done(change, result);
                }
            })?;
        Ok(Self {
            changes: Some(changes),
            thread: Some(thread),
        })
    }

    pub fn submit(&self, change: Change) {
        if let Some(changes) = &self.changes {
            // The thread takes changes until this sender is dropped.
            let _ = changes.send(change);
        }
    }
}

impl Drop for Saves {
    fn drop(&mut self) {
        self.changes = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
