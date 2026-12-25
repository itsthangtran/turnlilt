//! Uses the store one job at a time, off the main thread, because a job waits for the disk.

use std::sync::Arc;
use std::sync::mpsc::{self, Sender};

use turnlilt_core::Core;

use crate::worker::Worker;

type Save = Box<dyn FnOnce(&Core, &str) + Send>;

pub struct Saver {
    /// `None` only while it is dropped.
    saves: Option<Sender<Save>>,
    worker: Option<Worker>,
}

impl Saver {
    pub fn new(core: Arc<Core>) -> std::io::Result<Self> {
        let (saves, queue) = mpsc::channel::<Save>();
        let worker = Worker::spawn("turnlilt-save", move || {
            for (number, save) in queue.into_iter().enumerate() {
                save(&core, &format!("save-{number}"));
            }
        })?;
        Ok(Self {
            saves: Some(saves),
            worker: Some(worker),
        })
    }

    /// `save` gets a request ID. `finished` runs on the saver's thread.
    pub fn save<T: 'static>(
        &self,
        save: impl FnOnce(&Core, &str) -> T + Send + 'static,
        finished: impl FnOnce(T) + Send + 'static,
    ) {
        let save: Save = Box::new(move |core, request| finished(save(core, request)));
        if let Some(saves) = &self.saves {
            let _ = saves.send(save);
        }
    }
}

impl Drop for Saver {
    /// Waits for every save that was accepted, so that a drag just before Quit is kept, unless the
    /// disk hangs.
    fn drop(&mut self) {
        drop(self.saves.take());
        if let Some(worker) = self.worker.take() {
            worker.finish();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Duration;

    use turnlilt_core::Shortcut;

    use super::*;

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

    #[test]
    fn the_end_waits_for_a_save_that_is_still_running() {
        let profile = tempfile::tempdir().unwrap();
        let core = Arc::new(Core::open(profile.path()).unwrap());
        let saver = Saver::new(core).unwrap();
        let saved = Arc::new(AtomicBool::new(false));
        let done = Arc::clone(&saved);
        saver.save(
            move |_, _| {
                thread::sleep(Duration::from_millis(300)); // a slow disk
                done.store(true, Ordering::Relaxed);
            },
            |()| {},
        );
        drop(saver);
        assert!(saved.load(Ordering::Relaxed));
    }
}
