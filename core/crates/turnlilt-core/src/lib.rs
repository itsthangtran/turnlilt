//! Platform-neutral Turnlilt state and persistence.
//!
//! A native host opens one [`Core`] per profile and keeps it for the life of the process.
//! Clients call its public API directly. This crate never depends on them.

pub mod answers;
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

use answers::{AnswerSettings, SpeakingStyle};
pub use error::{CoreError, ErrorCode};
pub use placement::{Display, PanelPlacement, Rect, RelativeBounds};
pub use runtime::{KeptAudio, Platform, Recovered, State};
use runtime::{NoCapture, Runtime, Shared};
use session::{Destination, Event, Generation, MeetingSetup, NoteId, OperationId, Phase};
pub use shortcut::Shortcut;
pub use store::{ANSWER_INSTRUCTION, DATABASE_FILE, KeepAudio, Opacity, TextSize, V1_BACKUP_FILE};
use store::{CodeFolder, Store};
pub use text::UserText;
pub use visibility::{PanelEvent, PanelState, Presentation};

#[derive(Debug, Clone, PartialEq)]
pub struct Preferences {
    pub placement: PanelPlacement,
    /// `None` when the user turned the shortcut off.
    pub hide_shortcut: Option<Shortcut>,
    /// Applies to new recordings only.
    pub keep_audio: KeepAudio,
    pub captions: CaptionStyle,
    pub answers: AnswerSettings,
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
    /// Whether the panel hides while the screen is shared or recorded.
    pub hides_while_shared: bool,
}

impl Default for CaptionStyle {
    fn default() -> Self {
        Self {
            size: TextSize::default(),
            opacity: Opacity::default(),
            vietnamese: true,
            hides_while_shared: true,
        }
    }
}

/// The whole core. A client reads [`Core::state`] when [`Core::on_change`] wakes it.
///
/// Dropping it closes every input and finishes the queued store work, for at most a few seconds
/// when the disk hangs. After [`Core::quit`] wait for [`State::may_exit`] first; then the drop is
/// quick.
pub struct Core {
    store: Arc<Mutex<Store>>,
    runtime: Option<Runtime>,
    events: Sender<Notice>,
    delivery: Arc<Delivery>,
    event_thread: Option<JoinHandle<()>>,
}

enum Notice {
    Changed,
    End,
}

struct Wake {
    delivery: Arc<Delivery>,
    events: Sender<Notice>,
}

impl Wake {
    fn queue(&self) {
        if !self.delivery.change_waits.swap(true, Ordering::AcqRel) {
            let _ = self.events.send(Notice::Changed);
        }
    }
}

type Observers = Vec<(u64, Arc<dyn Fn() + Send + Sync>)>;

#[derive(Default)]
struct Delivery {
    observers: Mutex<Observers>,
    next_id: AtomicU64,
    change_waits: AtomicBool,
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
        let wake = Wake {
            delivery: Arc::clone(&delivery),
            events: events.clone(),
        };
        let runtime = Runtime::start(platform, &store, wake)?;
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
        let id = self.delivery.next_id.fetch_add(1, Ordering::Relaxed);
        lock(&self.delivery.observers).push((id, Arc::new(wake)));
        Subscription {
            delivery: Arc::downgrade(&self.delivery),
            id,
        }
    }

    /// The loudest recent microphone sample from 0 to 1, or `None` when the microphone does not
    /// record. Changes about 20 times a second without a wake, so read it at the display's pace.
    pub fn microphone_level(&self) -> Option<f32> {
        self.shared().level()
    }

    /// Starts a meeting in a new note of the chosen project. Like every action below it never waits,
    /// does nothing when it does not fit the state, and shows its result in [`Core::state`] when it
    /// returns.
    pub fn start_meeting(&self, setup: MeetingSetup) {
        self.shared().apply(Event::Start { setup });
    }

    /// Records again into a finished note, which stays in its project.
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
    pub fn set_keep_audio(&self, keep_audio: KeepAudio) -> Result<Preferences, CoreError> {
        self.write(|store| store.set_keep_audio(keep_audio))
    }

    /// How the captions look and whether they are translated. On failure the stored state is
    /// unchanged.
    pub fn set_captions(&self, captions: CaptionStyle) -> Result<Preferences, CoreError> {
        self.write(|store| store.set_captions(captions))
    }

    /// Turning it on is the consent of the user that his questions go to Claude Code, with what
    /// belongs to them. Turning it off takes it back.
    pub fn set_answers_on(&self, is_on: bool) -> Result<Preferences, CoreError> {
        self.write(|store| store.set_answers_on(is_on))
    }

    /// The style of every project that has none of its own.
    pub fn set_answer_style(&self, style: SpeakingStyle) -> Result<Preferences, CoreError> {
        self.write(|store| store.set_answer_style(style))
    }

    /// What the wording of answers should respect. White space around it does not count, and it can
    /// be empty. Fails with [`ErrorCode::RequestInvalid`] if it has more than
    /// [`ANSWER_INSTRUCTION`] characters or a line break.
    pub fn set_answer_instruction(&self, text: &str) -> Result<Preferences, CoreError> {
        self.write(|store| store.set_answer_instruction(text))
    }

    /// Translates finished lines for captions. `None` when this platform has no translator. The
    /// client calls it from published state, never on the path of the audio.
    pub fn translator(&self) -> Option<Arc<dyn caption::Translate>> {
        self.shared().translator()
    }

    /// Answers questions about a project. `None` when this platform has nothing for it. Only
    /// [`answers::Answers`] says when it may be asked.
    pub fn answerer(&self) -> Option<Arc<dyn answers::Answerer>> {
        self.shared().answerer()
    }

    /// Persists an explicit shortcut, or turns it off. On failure the stored state is unchanged.
    pub fn set_hide_shortcut(&self, shortcut: Option<Shortcut>) -> Result<Preferences, CoreError> {
        self.write(|store| {
            if shortcut.is_some_and(|shortcut| !shortcut.is_valid()) {
                return Err(CoreError::new(ErrorCode::RequestInvalid));
            }
            store.set_hide_shortcut(shortcut)
        })
    }

    /// Persists the position from the last [`Core::panel_moved`]. After a failure the panel keeps
    /// its position for this run, the stored state is unchanged and the call can be repeated.
    pub fn save_panel_placement(&self) -> Result<Preferences, CoreError> {
        self.write(|store| {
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

    /// Every project, in the order they were created. Any change of them shows in
    /// [`State::preferences`] when its call returns.
    pub fn projects(&self) -> Result<Vec<notes::Project>, CoreError> {
        lock(&self.store).projects()
    }

    /// Adds a project without a code folder, and does not choose it. White space around the name does
    /// not count. Fails with [`ErrorCode::NameInvalid`] or [`ErrorCode::NameTaken`].
    pub fn create_project(&self, name: &str) -> Result<notes::ProjectId, CoreError> {
        self.change_projects(|store| store.create_project(name))
    }

    /// Adds a project with this code folder, and does not choose it. It gets the name of the folder,
    /// with a number if that is taken. Nothing in the folder is read. Fails as
    /// [`Core::set_project_code`] does.
    pub fn create_project_from(&self, folder: &Path) -> Result<notes::ProjectId, CoreError> {
        let code = CodeFolder::find(folder)?;
        self.change_projects(|store| store.create_project_from(&code))
    }

    /// As [`Core::create_project`], and [`ErrorCode::NotFound`], like everything below that names a
    /// project.
    pub fn rename_project(&self, id: notes::ProjectId, name: &str) -> Result<(), CoreError> {
        self.change_projects(|store| store.rename_project(id, name))
    }

    /// Deletes a project and leaves its code folder alone. Its notes go to No Project. If it was
    /// chosen, none is.
    pub fn delete_project(&self, id: notes::ProjectId) -> Result<(), CoreError> {
        self.change_projects(|store| store.delete_project(id))
    }

    /// Sets the folder that answers read, or takes it away. Links are followed first. Fails with
    /// [`ErrorCode::RequestInvalid`] if the path is not absolute or is no folder, and with
    /// [`ErrorCode::CodeTaken`] if another project has the folder.
    pub fn set_project_code(
        &self,
        id: notes::ProjectId,
        folder: Option<&Path>,
    ) -> Result<(), CoreError> {
        let code = folder.map(CodeFolder::find).transpose()?;
        self.change_projects(|store| store.set_project_code(id, code.as_ref()))
    }

    /// `None` is the style of the user, see [`Core::set_answer_style`].
    pub fn set_project_style(
        &self,
        id: notes::ProjectId,
        style: Option<SpeakingStyle>,
    ) -> Result<(), CoreError> {
        self.change_projects(|store| store.set_project_style(id, style))
    }

    /// Answers use this project from now on, and new meetings belong to it. So does the meeting that
    /// prepares or records now, if there is one: its note moves, and the recording goes on. A meeting
    /// that was stopped stays where it is. `None` is No Project.
    pub fn choose_project(&self, id: Option<notes::ProjectId>) -> Result<(), CoreError> {
        self.change_projects(|store| store.choose_project(id, self.is_meeting_live()))
    }

    /// Moves a note to a project. `None` is No Project. If the note is the one of the meeting that
    /// prepares or records now, this also chooses the project, in one step. Otherwise the chosen one
    /// stays.
    pub fn move_note(
        &self,
        note: &notes::NoteId,
        project: Option<notes::ProjectId>,
    ) -> Result<(), CoreError> {
        self.change_projects(|store| store.move_note(note, project, self.is_meeting_live()))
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
            let was_deleted_meanwhile = sessions.is_empty();
            if !was_deleted_meanwhile {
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

    fn is_meeting_live(&self) -> bool {
        let phase = self.shared().state().meeting.phase;
        matches!(phase, Phase::Preparing | Phase::Recording)
    }

    fn change_projects<T>(
        &self,
        change: impl FnOnce(&mut Store) -> Result<(T, Preferences), CoreError>,
    ) -> Result<T, CoreError> {
        let mut locked_until_published = lock(&self.store);
        let (changed, preferences) = change(&mut locked_until_published)?;
        self.shared().change(|state| {
            state.preferences = preferences;
            state.library_revision += 1;
        });
        Ok(changed)
    }

    fn write(
        &self,
        change: impl FnOnce(&mut Store) -> Result<(Preferences, bool), CoreError>,
    ) -> Result<Preferences, CoreError> {
        let mut locked_until_published = lock(&self.store);
        let (preferences, changed) = change(&mut locked_until_published)?;
        if changed {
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
}

impl Drop for Core {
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
            Notice::Changed => delivery.change_waits.store(false, Ordering::Release),
            Notice::End => return,
        }
        let _in_flight = lock(&delivery.in_flight);
        let observers = lock(&delivery.observers).clone();
        for (id, wake) in observers {
            let subscribed = lock(&delivery.observers)
                .iter()
                .any(|(live, _)| *live == id);
            if subscribed {
                wake();
            }
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
