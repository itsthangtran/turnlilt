//! Sends preference changes to the core one at a time, off the main thread, because they wait for
//! the disk.

use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};

use turnlilt_core::{Core, CoreError, Preferences};

type Save = Box<dyn FnOnce(&Core, &str) + Send>;

pub struct Saver {
    /// `None` only while it is dropped.
    saves: Option<Sender<Save>>,
    thread: Option<JoinHandle<()>>,
}

impl Saver {
    pub fn new(core: Arc<Core>) -> std::io::Result<Self> {
        let (saves, queue) = mpsc::channel::<Save>();
        let thread = thread::Builder::new()
            .name("turnlilt-save".into())
            .spawn(move || {
                for (number, save) in queue.into_iter().enumerate() {
                    save(&core, &format!("save-{number}"));
                }
            })?;
        Ok(Self {
            saves: Some(saves),
            thread: Some(thread),
        })
    }

    /// `save` gets a request ID. `finished` runs on the saver's thread.
    pub fn save(
        &self,
        save: impl FnOnce(&Core, &str) -> Result<Preferences, CoreError> + Send + 'static,
        finished: impl FnOnce(Result<Preferences, CoreError>) + Send + 'static,
    ) {
        let save: Save = Box::new(move |core, request| finished(save(core, request)));
        if let Some(saves) = &self.saves {
            let _ = saves.send(save);
        }
    }
}

impl Drop for Saver {
    /// Waits for every save that was accepted, so that a drag just before Quit is kept.
    fn drop(&mut self) {
        drop(self.saves.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use turnlilt_core::Shortcut;

    #[test]
    fn accepted_saves_finish_in_order_before_the_profile_closes() {
        let profile = tempfile::tempdir().unwrap();
        let core = Arc::new(Core::open(profile.path()).unwrap());
        let saver = Saver::new(Arc::clone(&core)).unwrap();
        let (results, seen) = mpsc::channel();
        let keys = ['A', 'B', 'C'];
        for key in keys {
            let shortcut = Shortcut {
                key,
                ..Shortcut::DEFAULT
            };
            let results = results.clone();
            saver.save(
                move |core, request| core.set_hide_shortcut(request, Some(shortcut)),
                move |result| {
                    results
                        .send(result.unwrap().hide_shortcut.unwrap().key)
                        .unwrap()
                },
            );
        }
        drop((saver, results));
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), keys);
        // The saver no longer holds the core, so another one can open the profile.
        drop(Arc::try_unwrap(core).ok().unwrap());
        let core = Core::open(profile.path()).unwrap();
        assert_eq!(core.preferences().unwrap().hide_shortcut.unwrap().key, 'C');
    }
}
