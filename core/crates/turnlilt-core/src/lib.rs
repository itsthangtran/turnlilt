//! Platform-neutral Turnlilt state and persistence.
//!
//! A native host opens one [`Core`] per profile and keeps it for the life of the process.
//! Clients call its public API directly. This crate never depends on them.

pub mod audio;
pub mod caption;
pub mod captions;
mod error;
mod media;
pub mod notes;
mod placement;
mod runtime;
mod search;
pub mod session;
mod shortcut;
pub mod speech;
mod store;
mod text;
pub mod transcript;
mod visibility;

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::thread::{self, JoinHandle, ThreadId};
use std::time::Instant;

pub use error::{CoreError, ErrorCode};
pub use placement::{Display, PanelPlacement, Rect, RelativeBounds};
pub use runtime::{KeptAudio, Platform, Recovered, State};
use runtime::{NoCapture, Runtime, Shared};
use session::{Destination, Event, Generation, MeetingSetup, NoteId, OperationId};
pub use shortcut::Shortcut;
use store::Store;
pub use store::{DATABASE_FILE, KeepAudio, Opacity, TextSize, V1_BACKUP_FILE};
pub use text::UserText;
pub use visibility::{PanelEvent, PanelState, Presentation};

const MAX_REQUEST_ID_BYTES: usize = 128;

#[derive(Debug, Clone, PartialEq)]
pub struct Preferences {
    pub placement: PanelPlacement,
    /// `None` when the user turned the shortcut off.
    pub hide_shortcut: Option<Shortcut>,
    /// Applies to new recordings only.
    pub keep_audio: KeepAudio,
    pub captions: CaptionStyle,
    /// Increases with every committed change. Clients drop states older than the one shown.
    pub revision: u64,
}

/// How the panel shows what is said in the call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptionStyle {
    pub size: TextSize,
    pub opacity: Opacity,
    /// Whether finished lines get a Vietnamese translation.
    pub vietnamese: bool,
}

impl Default for CaptionStyle {
    fn default() -> Self {
        Self {
            size: TextSize::default(),
            opacity: Opacity::default(),
            vietnamese: true,
        }
    }
}

/// Receives committed preference changes in revision order on the core's event thread.
pub trait PreferencesObserver: Send + Sync {
    fn preferences_changed(&self, preferences: Preferences);
}

/// The whole core. A client reads [`Core::state`] when [`Core::on_change`] wakes it.
///
/// Dropping it closes every input and finishes the queued store work, for at most a few seconds
/// when the disk hangs. After [`Core::quit`] wait for [`State::may_exit`] first; then the drop is
/// quick.
pub struct Core {
    store: Arc<Mutex<Store>>,
    /// `None` only while the core is dropped.
    runtime: Option<Runtime>,
    events: Sender<Notice>,
    delivery: Arc<Delivery>,
    event_thread: Option<JoinHandle<()>>,
}

/// What the event thread delivers.
enum Notice {
    Preferences(Preferences),
    /// The state changed. At most one waits.
    Changed,
    End,
}

#[derive(Clone)]
enum Observer {
    Preferences(Arc<dyn PreferencesObserver>),
    Change(Arc<dyn Fn() + Send + Sync>),
}

type Observers = Vec<(u64, Observer)>;

#[derive(Default)]
struct Delivery {
    observers: Mutex<Observers>,
    next_id: AtomicU64,
    /// A [`Notice::Changed`] waits.
    changed: AtomicBool,
    /// Held while one event is delivered, so `cancel` can wait for an in-flight callback.
    in_flight: Mutex<()>,
    thread: OnceLock<ThreadId>,
}

impl Core {
    /// Opens the profile for an app that cannot record. See [`Core::open_with`].
    pub fn open(profile_dir: &Path) -> Result<Self, CoreError> {
        Self::open_with(profile_dir, Arc::new(NoCapture(Instant::now())))
    }

    /// Opens the profile's store and finishes what an earlier run left. Fails if another core holds
    /// the store; never creates a fallback.
    pub fn open_with(profile_dir: &Path, platform: Arc<dyn Platform>) -> Result<Self, CoreError> {
        let store = Arc::new(Mutex::new(Store::open(profile_dir)?));
        let delivery = Arc::new(Delivery::default());
        let (events, receiver) = mpsc::channel();
        let wake = {
            let (delivery, events) = (Arc::clone(&delivery), events.clone());
            move || {
                if !delivery.changed.swap(true, Ordering::AcqRel) {
                    let _ = events.send(Notice::Changed);
                }
            }
        };
        let runtime = Runtime::start(platform, &store, Box::new(wake))?;
        let event_thread = thread::Builder::new()
            .name("turnlilt-events".into())
            .spawn({
                let delivery = Arc::clone(&delivery);
                move || deliver(&delivery, receiver)
            })
            .map_err(|_| CoreError::new(ErrorCode::CoreUnavailable))?;
        let _ = delivery.thread.set(event_thread.thread().id());
        Ok(Self {
            store,
            runtime: Some(runtime),
            events,
            delivery,
            event_thread: Some(event_thread),
        })
    }

    /// What to show now. Never waits for the disk or a device.
    pub fn state(&self) -> Arc<State> {
        self.shared().state()
    }

    /// Calls back on the core's event thread after the state changed, with no lock held. Several
    /// changes may cause one call. Subscribe first and then read the state.
    pub fn on_change(&self, wake: impl Fn() + Send + Sync + 'static) -> Subscription {
        self.observe(Observer::Change(Arc::new(wake)))
    }

    /// The loudest recent microphone sample from 0 to 1, or `None` when the microphone does not
    /// record. Changes about 20 times a second without a wake, so read it at the display's pace.
    pub fn microphone_level(&self) -> Option<f32> {
        self.shared().level()
    }

    /// Starts a meeting in a new note. Like every action below it never waits, does nothing when
    /// it does not fit the state, and shows its result in [`Core::state`] when it returns.
    pub fn start_meeting(&self, setup: MeetingSetup) {
        self.shared().apply(Event::Start { setup });
    }

    /// Records again into a finished note.
    pub fn resume_meeting(&self, note: NoteId, setup: MeetingSetup) {
        self.shared().apply(Event::Resume { note, setup });
    }

    /// Stops whatever records, prepares or waits to start. No later audio counts.
    pub fn stop_meeting(&self) {
        self.shared().apply(Event::Stop);
    }

    /// The app offers a meeting to the user. The speech engine loads early, so that the first words
    /// come soon. Pair it with [`Core::offer_ended`].
    pub fn meeting_offered(&self) {
        self.shared().offered(true);
    }

    /// The offer is gone, accepted or not. A minute later the engine gives its memory back, if no
    /// other offer or meeting came.
    pub fn offer_ended(&self) {
        self.shared().offered(false);
    }

    /// Ends the meeting `from` and starts the destination, as the user confirmed.
    pub fn switch_meeting(&self, from: Generation, destination: Destination) {
        self.shared().apply(Event::Switch { from, destination });
    }

    /// Keeps the current meeting instead of the pending switch.
    pub fn keep_recording(&self, switch: OperationId) {
        self.shared().apply(Event::KeepRecording { switch });
    }

    /// The user has seen the outcome and problem of the state whose `meeting` has this revision, or
    /// a panel that showed exactly them closed by itself. Pass the revision that was on screen,
    /// not the newest one, because whatever appeared later stays. A message that waits behind
    /// [`session::Problem::InputMayBeOpen`] stays too, and that problem goes only when the input
    /// closes. So the panel can stay for as long as the app runs: always offer Hide.
    pub fn acknowledge(&self, meeting_revision: u64) {
        self.shared().apply(Event::Acknowledge {
            revision: meeting_revision,
        });
    }

    /// The system is about to sleep. Ends the recording. Nothing starts on wake.
    pub fn sleeping(&self) {
        self.shared().apply(Event::Sleep);
    }

    /// The system woke, or its clock changed.
    pub fn woke(&self) {
        self.shared().woke();
    }

    /// Stops and admits nothing more. [`State::may_exit`] answers.
    pub fn quit(&self) {
        self.shared().apply(Event::Quit);
    }

    pub fn preferences(&self) -> Result<Preferences, CoreError> {
        lock(&self.store).preferences()
    }

    /// How long new recordings keep their audio. A recording in progress keeps its own setting. On
    /// failure the stored state is unchanged.
    pub fn set_keep_audio(
        &self,
        request_id: &str,
        keep_audio: KeepAudio,
    ) -> Result<Preferences, CoreError> {
        self.write(request_id, |store| store.set_keep_audio(keep_audio))
    }

    /// How the captions look and whether they are translated. On failure the stored state is
    /// unchanged.
    pub fn set_captions(
        &self,
        request_id: &str,
        captions: CaptionStyle,
    ) -> Result<Preferences, CoreError> {
        self.write(request_id, |store| store.set_captions(captions))
    }

    /// Translates finished lines for captions. `None` when this platform has no translator. The
    /// client calls it from published state, never on the path of the audio.
    pub fn translator(&self) -> Option<Arc<dyn caption::Translate>> {
        self.shared().translator()
    }

    /// Persists an explicit shortcut, or turns it off. On failure the stored state is unchanged.
    pub fn set_hide_shortcut(
        &self,
        request_id: &str,
        shortcut: Option<Shortcut>,
    ) -> Result<Preferences, CoreError> {
        self.write(request_id, |store| {
            if shortcut.is_some_and(|shortcut| !shortcut.is_valid()) {
                return Err(CoreError::new(ErrorCode::RequestInvalid));
            }
            store.set_hide_shortcut(shortcut)
        })
    }

    /// Persists the position from the last [`Core::panel_moved`]. After a failure the panel keeps
    /// its position for this run, the stored state is unchanged and the call can be repeated.
    pub fn save_panel_placement(&self, request_id: &str) -> Result<Preferences, CoreError> {
        self.write(request_id, |store| {
            let placement = lock(&self.shared().panel).placement.saved.clone();
            store.save_placement(&placement)
        })
    }

    /// Every note, newest first. Reads the disk, so call it off the main thread, like everything
    /// below up to [`Core::search`]. [`State::library_revision`] says when to read it again.
    pub fn notes(&self) -> Result<Vec<notes::NoteSummary>, CoreError> {
        lock(&self.store).notes()
    }

    /// One note with the words of its sessions, and their Vietnamese.
    pub fn note(&self, id: &notes::NoteId) -> Result<notes::Note, CoreError> {
        lock(&self.store).note(id)
    }

    /// Every folder, in the order they were created.
    pub fn folders(&self) -> Result<Vec<notes::Folder>, CoreError> {
        lock(&self.store).folders()
    }

    /// Adds a folder. White space around the name does not count. Fails with
    /// [`ErrorCode::NameInvalid`] or [`ErrorCode::NameTaken`].
    pub fn create_folder(&self, name: &str) -> Result<notes::FolderId, CoreError> {
        self.arrange(|store| store.create_folder(name))
    }

    /// As [`Core::create_folder`], and [`ErrorCode::NotFound`].
    pub fn rename_folder(&self, id: notes::FolderId, name: &str) -> Result<(), CoreError> {
        self.arrange(|store| store.rename_folder(id, name))
    }

    /// Deletes a folder. Its notes go to No Folder.
    pub fn delete_folder(&self, id: notes::FolderId) -> Result<(), CoreError> {
        self.arrange(|store| store.delete_folder(id))
    }

    /// Files a note, also while it records. `None` is No Folder.
    pub fn move_note(
        &self,
        note: &notes::NoteId,
        folder: Option<notes::FolderId>,
    ) -> Result<(), CoreError> {
        self.arrange(|store| store.move_note(note, folder))
    }

    /// Changes the stored title. A meeting that records keeps the one it started with in
    /// [`State::meeting`]. Fails with [`ErrorCode::NameInvalid`] or [`ErrorCode::NotFound`].
    pub fn rename_note(&self, note: &notes::NoteId, title: &str) -> Result<(), CoreError> {
        self.arrange(|store| store.rename_note(note, title))
    }

    /// Deletes a note for good, with its words, its Vietnamese and its kept audio. Fails with
    /// [`ErrorCode::NoteInUse`] while it records or saves. Audio that the disk does not give up now
    /// is tried again every hour and at every launch, and [`State::undeleted_audio`] counts it.
    /// The backups that earlier updates left go too, because they have its words.
    pub fn delete_note(&self, note: &notes::NoteId) -> Result<(), CoreError> {
        self.arrange(|store| store.delete_note(note))?;
        self.shared().woke();
        Ok(())
    }

    /// Finds the notes with all these words, newest first. A word counts from its beginning, so "roll"
    /// finds "rollout", without regard to case and accents. The words must be together in the title
    /// or in one sentence. Gives at most `most_lines` lines of each note. Other work can use the store
    /// in between.
    pub fn search(&self, words: &str, most_lines: usize) -> Result<Vec<notes::Found>, CoreError> {
        let Some(query) = search::Query::new(words) else {
            return Ok(Vec::new());
        };
        let titles = lock(&self.store).titles()?;
        let mut found = Vec::new();
        for title in titles {
            let sessions = lock(&self.store).spoken(&title.note)?;
            // Without a session it was deleted since the titles were read.
            if !sessions.is_empty() {
                found.extend(query.look_in(title, &sessions, most_lines));
            }
        }
        Ok(found)
    }

    /// Stores the Vietnamese that [`captions::Captions::take_whole`] gives, also after Stop. Call it at
    /// once and on any thread. It never waits, and the meeting is saved first. A translation is
    /// dropped if its note is gone or its words were corrected.
    pub fn keep_translations(&self, whole: Vec<captions::WholeTranslation>) {
        if !whole.is_empty() {
            self.shared().keep_translations(whole);
        }
    }

    fn arrange<T>(
        &self,
        change: impl FnOnce(&mut Store) -> Result<T, CoreError>,
    ) -> Result<T, CoreError> {
        let changed = change(&mut lock(&self.store))?;
        self.shared().library_changed();
        Ok(changed)
    }

    fn write(
        &self,
        request_id: &str,
        change: impl FnOnce(&mut Store) -> Result<(Preferences, bool), CoreError>,
    ) -> Result<Preferences, CoreError> {
        if request_id.is_empty() || request_id.len() > MAX_REQUEST_ID_BYTES {
            return Err(CoreError::new(ErrorCode::RequestInvalid));
        }
        let mut store = lock(&self.store);
        let (preferences, changed) =
            change(&mut store).map_err(|error| error.with_request(request_id))?;
        if changed {
            // Queued under the store lock so events keep commit order; delivered without it.
            let _ = self.events.send(Notice::Preferences(preferences.clone()));
            let preferences = preferences.clone();
            self.shared()
                .change(|state| state.preferences = preferences);
        }
        Ok(preferences)
    }

    /// Applies one observation or user action and returns what may be on screen. Never waits for
    /// the disk. [`PanelEvent::Hide`] works whenever a panel exists, whatever the meeting does or
    /// says.
    pub fn panel_event(&self, event: PanelEvent) -> PanelState {
        self.shared().panel_event(event)
    }

    /// Where a panel of this size belongs, visible or not. `None` when no display is usable.
    pub fn panel_frame(&self, displays: &[Display], width: f64, height: f64) -> Option<Rect> {
        lock(&self.shared().panel)
            .placement
            .frame(displays, width, height)
    }

    /// Records that the user moved the panel. Report explicit moves only, never a move by the
    /// system or the app. Returns false when no display can take it.
    pub fn panel_moved(&self, displays: &[Display], frame: Rect) -> bool {
        lock(&self.shared().panel).placement.moved(displays, frame)
    }

    fn shared(&self) -> &Shared {
        let runtime = self.runtime.as_ref();
        runtime.expect("only taken by drop").shared()
    }

    pub fn subscribe(&self, observer: Arc<dyn PreferencesObserver>) -> Subscription {
        self.observe(Observer::Preferences(observer))
    }

    fn observe(&self, observer: Observer) -> Subscription {
        let id = self.delivery.next_id.fetch_add(1, Ordering::Relaxed);
        lock(&self.delivery.observers).push((id, observer));
        Subscription {
            delivery: Arc::downgrade(&self.delivery),
            id,
        }
    }
}

impl Drop for Core {
    /// Delivers queued events, then stops the event thread before the store closes.
    fn drop(&mut self) {
        drop(self.runtime.take());
        let _ = self.events.send(Notice::End);
        if let Some(event_thread) = self.event_thread.take()
            && event_thread.thread().id() != thread::current().id()
        {
            let _ = event_thread.join();
        }
    }
}

/// Detaches its observer on [`Subscription::cancel`] or drop.
pub struct Subscription {
    delivery: Weak<Delivery>,
    id: u64,
}

impl Subscription {
    /// After this returns no further callback reaches the observer. Outside a callback it
    /// waits for an in-flight delivery; inside one it only prevents later deliveries.
    pub fn cancel(&self) {
        let Some(delivery) = self.delivery.upgrade() else {
            return;
        };
        // Foreign destructors may detach another subscription. Release outside the registry lock.
        let removed = {
            let mut observers = lock(&delivery.observers);
            observers
                .iter()
                .position(|(id, _)| *id == self.id)
                .map(|index| observers.remove(index))
        };
        drop(removed);
        if delivery.thread.get() != Some(&thread::current().id()) {
            drop(lock(&delivery.in_flight));
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn deliver(delivery: &Delivery, events: Receiver<Notice>) {
    for notice in events {
        match notice {
            // Cleared first, so that a change during the calls wakes the clients again.
            Notice::Changed => delivery.changed.store(false, Ordering::Release),
            Notice::End => return,
            Notice::Preferences(_) => {}
        }
        let _in_flight = lock(&delivery.in_flight);
        let observers = lock(&delivery.observers).clone();
        for (id, observer) in observers {
            let subscribed = lock(&delivery.observers)
                .iter()
                .any(|(live, _)| *live == id);
            if subscribed {
                match (observer, &notice) {
                    (Observer::Preferences(observer), Notice::Preferences(preferences)) => {
                        observer.preferences_changed(preferences.clone());
                    }
                    (Observer::Change(wake), Notice::Changed) => wake(),
                    _ => {}
                }
            }
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
