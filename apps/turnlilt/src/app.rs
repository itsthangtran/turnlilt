//! The state behind every window, and the life of the app.

use std::rc::Rc;
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Instant, SystemTime};

use objc2::MainThreadMarker;
use rune::{App, AppHandle, AppSpec, QuitResponse, Tx, el};
use turnlilt_core::session::{Destination, Generation, NoteId, OutcomeKind, Phase};
use turnlilt_core::{
    Core, CoreError, KeepAudio, PanelEvent, PanelState, Preferences, Presentation, Shortcut, State,
    Subscription, UserText,
};

use crate::capture::{can_capture, open_core};
use crate::countdown::Countdown;
use crate::launch::LaunchOptions;
use crate::meeting_text::{self, Fix, Glyph, Menu};
use crate::messages;
use crate::note_window::NotePane;
use crate::platform::{
    self, HideShortcut, LivePanel, MenuState, Observation, ShortcutStatus, StatusItem, Timer,
};
use crate::reply::{Content, Reply};
use crate::sample::{self, SampleAction, SampleMeeting};
use crate::saver::Saver;
use crate::settings::Settings;
use crate::sharing_warning::{self, show_warning};
use crate::switch_question::{self, Leaving};
use crate::windows::{self, WindowId};

/// What the clients show. Lives on the main thread.
pub struct Ui {
    pub options: LaunchOptions,
    pub core: Option<Arc<Core>>,
    /// The newest state of the core.
    pub state: Option<Arc<State>>,
    pub panel: PanelState,
    /// The shortcut is saved but another app or macOS has it.
    pub shortcut_taken: bool,
    /// A shortcut change waits for the core.
    pub saving_shortcut: bool,
    pub settings: Settings,
    pub note: NotePane,
    /// The question about sharing that is on the screen.
    pub warning: Option<sharing_warning::Open>,
    pub(crate) problems: Problems,
    /// Set once Quit was chosen. Nothing new is accepted from then on.
    quitting: bool,
    subscription: Option<Subscription>,
    pub(crate) saver: Option<Saver>,
    opening: Option<JoinHandle<()>>,
    /// The newest reply. It shows only while a meeting records.
    reply: Reply,
    countdown: Countdown,
    /// The page of System Settings that macOS did not open.
    refused: Option<Fix>,
    /// The question whether to leave a meeting.
    pub leaving: Option<Leaving>,
    /// Counts them, because each has a window of its own.
    pub questions: u64,
    sample: SampleMeeting,
    /// Brings what other threads finished back to the main thread.
    pub app: Option<AppHandle<Self>>,
    /// Whether Tab reaches every control. Tests answer for macOS.
    pub keyboard_navigation: fn() -> bool,
    /// Absent in tests, which have no menu bar and open no panel.
    native: Option<Native>,
}

struct Native {
    app: AppHandle<Ui>,
    main: MainThreadMarker,
    status: StatusItem,
    /// Exists once the profile is open.
    panel: Option<LivePanel>,
    shortcut: HideShortcut,
    /// Ends the time that a saved meeting shows.
    timer: Option<Timer>,
    /// Opens the menu again.
    menu_opens: Option<Timer>,
    _keyboard: Observation,
    _sleep: Option<[Observation; 2]>,
}

/// Only the first one present is shown.
#[derive(Debug, Default)]
pub(crate) struct Problems {
    pub profile: Option<&'static str>,
    pub shortcut_not_saved: bool,
    pub placement_not_saved: bool,
    pub shortcut_taken: Option<Shortcut>,
}

impl Problems {
    fn first(&self) -> Option<String> {
        self.profile
            .or(self
                .shortcut_not_saved
                .then_some(messages::SHORTCUT_NOT_SAVED))
            .or(self
                .placement_not_saved
                .then_some(messages::PLACEMENT_NOT_SAVED))
            .map(str::to_owned)
            .or_else(|| self.shortcut_taken.map(messages::shortcut_taken))
    }
}

/// Chosen in the menu, on the panel or with the shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Settings,
    Hide,
    Show,
    Stop,
    Start,
    /// Opens the page of System Settings that can remove the problem.
    Fix,
    /// The user has read the state of the meeting with this revision.
    Dismiss(u64),
    AskToSwitch,
    KeepRecording,
    OpenNote,
    /// The user came to the panel or left it.
    Attention,
    /// The saved meeting showed for long enough.
    CountdownOver,
    /// The user put the panel somewhere else.
    PanelMoved,
    /// The user is about to see the menu.
    MenuOpens,
    /// The same letter can be on another key now.
    KeyboardChanged,
    Sample(SampleAction),
}

/// Runs until Quit.
pub fn run(options: LaunchOptions) {
    let spec = AppSpec::without_init("Turnlilt", (420.0, 140.0), |_: &Ui, _| el());
    let spec = AppSpec {
        families: ("system-ui", "ui-monospace"),
        ..spec
    };
    let app = App::new(spec)
        .accessory()
        .windowless()
        // For Command-W and the editing keys. macOS shows the menus only while a window is active.
        .standard_menus()
        .args([]) // Rune has flags of its own. The command line is Turnlilt's.
        .on_quit_request(|ui, _| ui.quit());
    let handle = app.handle();
    let app = app.init({
        let handle = handle.clone();
        move || {
            let mut ui = Ui::new(options);
            ui.native = Some(Native::new(handle.clone()));
            ui.app = Some(handle.clone());
            ui.open(handle);
            ui
        }
    });
    app.run();
}

/// Sends a command to the state. AppKit calls back on the main thread, where the state may be in
/// use, so the command runs in the next turn of the event loop.
fn sender(app: &AppHandle<Ui>) -> impl Fn(Command) + Clone + 'static {
    let app = app.clone();
    move |command| app.update(move |ui, tx| ui.run(command, tx))
}

impl Native {
    fn new(app: AppHandle<Ui>) -> Self {
        let main = MainThreadMarker::new().expect("the interface starts on the main thread");
        let run = sender(&app);
        let (hide, keyboard) = (run.clone(), run.clone());
        Self {
            main,
            status: StatusItem::new(main, run),
            panel: None,
            shortcut: HideShortcut::new(main, move || hide(Command::Hide)),
            timer: None,
            menu_opens: None,
            _sleep: None,
            _keyboard: platform::observe_keyboard(move || keyboard(Command::KeyboardChanged)),
            app,
        }
    }
}

impl Ui {
    /// Before the profile is open.
    pub fn new(options: LaunchOptions) -> Self {
        Self {
            options,
            core: None,
            state: None,
            panel: PanelState {
                presentation: Presentation::NoMeeting,
                warning: None,
                revision: 0,
            },
            shortcut_taken: false,
            saving_shortcut: false,
            settings: Settings::default(),
            note: NotePane::default(),
            warning: None,
            problems: Problems::default(),
            quitting: false,
            subscription: None,
            saver: None,
            opening: None,
            reply: Reply::listening(),
            countdown: Countdown::default(),
            refused: None,
            leaving: None,
            questions: 0,
            sample: SampleMeeting::default(),
            app: None,
            keyboard_navigation: platform::keyboard_navigation,
            native: None,
        }
    }

    pub fn preferences(&self) -> Option<&Preferences> {
        self.state.as_ref().map(|state| &state.preferences)
    }

    /// What the user should know first, in the words of the menu.
    pub fn problem(&self) -> Option<String> {
        self.problems.first()
    }

    /// Opens the profile off the main thread, because it can wait for the disk.
    fn open(&mut self, app: AppHandle<Self>) {
        let options = self.options.clone();
        let opening = thread::Builder::new()
            .name("turnlilt-open".into())
            .spawn(move || {
                let core = open_core(&options);
                app.update(move |ui, tx| ui.opened(core, tx));
            });
        match opening {
            Ok(opening) => self.opening = Some(opening),
            Err(_) => self.fail(messages::UNEXPECTED),
        }
    }

    pub fn opened(&mut self, core: Result<Core, CoreError>, tx: &mut Tx) {
        self.opening = None;
        if self.quitting {
            return;
        }
        let core = match core {
            Ok(core) => Arc::new(core),
            Err(error) => return self.fail(messages::profile_problem(&error)),
        };
        let Ok(saver) = Saver::new(Arc::clone(&core)) else {
            return self.fail(messages::UNEXPECTED);
        };
        self.saver = Some(saver);
        if let Some(app) = self.app.clone() {
            // Subscribed first, so that no change is missed.
            self.subscription = Some(core.on_change(move || app.update(Self::refresh)));
        }
        if let Some(native) = &mut self.native {
            let run = Rc::new(sender(&native.app));
            native.panel = Some(LivePanel::new(native.main, Arc::clone(&core), run));
            if self.options.sample_meeting {
                native.status.add_sample();
            }
            // Straight to the core, because the Mac sleeps when these have returned.
            let (sleeps, wakes) = (Arc::clone(&core), Arc::clone(&core));
            let observations =
                platform::observe_sleep(move || sleeps.sleeping(), move || wakes.woke());
            native._sleep = Some(observations);
        }
        self.core = Some(core);
        self.refresh(tx);
        self.read_note(None);
        if self.options.sample_meeting {
            self.run(Command::Start, tx);
        }
    }

    fn fail(&mut self, problem: &'static str) {
        self.problems.profile = Some(problem);
        self.render();
    }

    /// Shows the newest state of the core.
    pub fn refresh(&mut self, tx: &mut Tx) {
        let Some(core) = &self.core else { return };
        let state = core.state();
        self.panel = state.panel;
        let ended = self.note.follow(&state);
        if self.options.sample_meeting
            && let Some(first) = self.sample.follow(state.meeting.generation)
        {
            self.reply = first;
        }
        self.state = Some(state);
        switch_question::follow(self);
        if ended.is_some() {
            self.read_note(ended);
        }
        show_warning(self, self.panel.warning, tx);
        self.register_shortcut();
        self.render();
    }

    /// Holds the saved shortcut. Tries again when another app had it.
    pub fn register_shortcut(&mut self) {
        let saved = self
            .preferences()
            .and_then(|preferences| preferences.hide_shortcut);
        if let Some(native) = &mut self.native {
            native.shortcut.register(saved);
            self.shortcut_taken = native.shortcut.status == ShortcutStatus::Unavailable;
        }
        self.problems.shortcut_taken = saved.filter(|_| self.shortcut_taken);
    }

    fn render(&mut self) {
        let problem = self.problem();
        let next = can_capture(&self.options).then(|| self.next_meeting().setup.title);
        let Some(native) = &self.native else { return };
        let presentation = self.panel.presentation;
        let meeting = self.state.as_ref().map(|state| &state.meeting);
        let mut menu = Menu::default();
        let mut glyph = Glyph::default();
        let mut has_note = false;
        if let Some(meeting) = meeting {
            let visible = presentation == Presentation::Visible;
            menu = meeting_text::menu(meeting, visible, SystemTime::now());
            glyph = meeting_text::glyph(meeting);
            has_note = match &meeting.outcome {
                Some(outcome) => outcome.kind != OutcomeKind::NotSaved,
                None => matches!(meeting.phase, Phase::Recording | Phase::Stopping),
            };
            if let Some(panel) = &native.panel {
                let content = Content::new(&self.reply, meeting_text::panel(meeting));
                panel.render(presentation, content, meeting.revision);
            }
        }
        let refused = self.refused.filter(|page| menu.fix == Some(*page));
        let active = native.shortcut.status == ShortcutStatus::Active;
        native.status.render(&MenuState {
            meeting: &menu,
            revision: meeting.map_or(0, |meeting| meeting.revision),
            glyph: &glyph,
            next: next.as_ref().map(UserText::as_str),
            can_capture: can_capture(&self.options),
            has_note,
            presentation,
            shortcut: native.shortcut.shortcut.filter(|_| active),
            fix_path: refused.map(Fix::path),
            problem: problem.as_deref(),
            settings_enabled: self.state.is_some(),
        });
        self.count_down();
    }

    /// Counts the time in which the panel says that a meeting was saved and the user does nothing
    /// with it. The menu says it instead while the panel is hidden.
    fn count_down(&mut self) {
        let Some(native) = &mut self.native else {
            return;
        };
        let meeting = self.state.as_ref().map(|state| &state.meeting);
        let saved = meeting.filter(|meeting| {
            let outcome = meeting.outcome.as_ref().map(|outcome| outcome.kind);
            meeting.phase == Phase::Idle
                && meeting.problem.is_none()
                && outcome == Some(OutcomeKind::Saved)
        });
        let busy = native.panel.as_ref().is_none_or(LivePanel::has_attention);
        let paused = busy || self.panel.presentation != Presentation::Visible;
        let saved = saved.map(|meeting| meeting.revision);
        let left = self.countdown.update(saved, paused, Instant::now());
        native.timer = left.map(|left| {
            let run = sender(&native.app);
            Timer::after(native.main, left, move || run(Command::CountdownOver))
        });
    }

    /// Asks the core for something and shows what became of it.
    fn meeting(&mut self, tx: &mut Tx, ask: impl FnOnce(&Core)) {
        if let Some(core) = &self.core {
            ask(core);
        }
        self.refresh(tx);
    }

    /// The meeting that records now, and its title.
    pub fn recording(&self) -> Option<(Generation, String)> {
        let state = &self.state.as_ref()?.meeting;
        let meeting = state
            .meeting
            .as_ref()
            .filter(|_| state.phase == Phase::Recording)?;
        Some((state.generation, meeting.title.as_str().to_owned()))
    }

    fn next_meeting(&self) -> Destination {
        let state = self.state.as_ref();
        let current = state.and_then(|state| state.meeting.meeting.as_ref());
        sample::destination(current.map(|meeting| meeting.title.as_str()))
    }

    pub fn switch_meeting(&mut self, from: Generation, to: Destination, tx: &mut Tx) {
        self.meeting(tx, |core| core.switch_meeting(from, to));
    }

    /// Start comes back, so that the user can try again after changing the setting.
    fn open_fix(&mut self, tx: &mut Tx) {
        let Some(state) = self.state.clone() else {
            return;
        };
        let fix = meeting_text::menu(&state.meeting, true, SystemTime::now()).fix;
        let Some(page) = fix else { return };
        if platform::open_settings_page(page) {
            self.refused = None;
            self.meeting(tx, |core| core.acknowledge(state.meeting.revision));
            return;
        }
        self.refused = Some(page);
        self.render();
        if let Some(native) = &mut self.native {
            native.menu_opens = Some(native.status.open_again());
        }
    }

    pub fn run(&mut self, command: Command, tx: &mut Tx) {
        if self.quitting {
            return;
        }
        match command {
            Command::Settings => windows::open(tx, WindowId::Settings),
            Command::Hide => self.panel_event(PanelEvent::Hide, tx),
            Command::Show => self.panel_event(PanelEvent::Show, tx),
            Command::Stop => self.meeting(tx, Core::stop_meeting),
            Command::PanelMoved => {
                self.save(Request::Placement, |core, id| core.save_panel_placement(id))
            }
            Command::MenuOpens => {
                if self.shortcut_taken {
                    self.register_shortcut();
                }
                self.render(); // the menu says how long the meeting has been recording
            }
            Command::KeyboardChanged => {
                if let Some(native) = &mut self.native {
                    native.shortcut.keyboard_changed();
                }
                self.register_shortcut();
                self.render();
            }
            Command::Start => {
                self.meeting(tx, |core| core.start_meeting(sample::setup()));
            }
            Command::Fix => self.open_fix(tx),
            Command::Dismiss(revision) => self.meeting(tx, |core| core.acknowledge(revision)),
            Command::AskToSwitch => {
                let to = self.next_meeting();
                switch_question::ask(self, to, tx);
            }
            Command::KeepRecording => {
                let state = self.state.as_ref();
                let pending = state.and_then(|state| state.meeting.switch.as_ref());
                if let Some(switch) = pending.map(|switch| switch.id) {
                    self.meeting(tx, |core| core.keep_recording(switch));
                }
            }
            Command::OpenNote => windows::open(tx, WindowId::Note),
            Command::Attention => self.count_down(),
            Command::CountdownOver => match self.countdown.ended(Instant::now()) {
                Some(revision) => self.meeting(tx, |core| core.acknowledge(revision)),
                None => self.count_down(),
            },
            Command::Sample(action) => self.act(action, tx),
        }
    }

    /// Reports an event and shows what the core allows.
    pub fn panel_event(&mut self, event: PanelEvent, tx: &mut Tx) {
        if let Some(core) = &self.core {
            core.panel_event(event);
        }
        self.refresh(tx);
    }

    fn act(&mut self, action: SampleAction, tx: &mut Tx) {
        match action {
            SampleAction::NextReply => {
                self.reply = self.sample.next_reply();
                self.render();
            }
            SampleAction::StartSharing => {
                let event = self.sample.start_sharing();
                self.panel_event(event, tx);
            }
            SampleAction::EndSharing => {
                if let Some(event) = self.sample.end_sharing() {
                    self.panel_event(event, tx);
                }
            }
            SampleAction::SwitchWithoutAsking => {
                if let Some((from, _)) = self.recording() {
                    let to = self.next_meeting();
                    self.switch_meeting(from, to, tx);
                }
            }
        }
    }

    /// Saves the shortcut, or turns it off. One change at a time.
    pub fn set_hide_shortcut(&mut self, shortcut: Option<Shortcut>) {
        if !self.saving_shortcut && self.state.is_some() {
            self.saving_shortcut = true;
            self.save(Request::Shortcut, move |core, id| {
                core.set_hide_shortcut(id, shortcut)
            });
        }
    }

    /// Saves how long new recordings keep their audio. One change at a time.
    pub fn set_keep_audio(&mut self, keep_audio: KeepAudio) {
        if !self.settings.saving_keep_audio && self.state.is_some() {
            self.settings.saving_keep_audio = true;
            self.save(Request::KeepAudio, move |core, id| {
                core.set_keep_audio(id, keep_audio)
            });
        }
    }

    /// Reads this note for the note window, or the newest one.
    fn read_note(&self, note: Option<NoteId>) {
        let (Some(saver), Some(app)) = (&self.saver, self.app.clone()) else {
            return;
        };
        let read = move |core: &Core, _: &str| match note {
            Some(note) => core.note(&note).map(Some),
            None => core.notes().and_then(|notes| {
                let newest = notes.first();
                newest.map(|note| core.note(&note.id)).transpose()
            }),
        };
        saver.save(read, move |note| {
            app.update(move |ui, _| ui.note.opened(note));
        });
    }

    fn save(
        &self,
        request: Request,
        save: impl FnOnce(&Core, &str) -> Result<Preferences, CoreError> + Send + 'static,
    ) {
        let (Some(saver), Some(app)) = (&self.saver, self.app.clone()) else {
            return;
        };
        saver.save(save, move |result| {
            app.update(move |ui, tx| ui.saved(request, result.is_err(), tx));
        });
    }

    pub fn saved(&mut self, request: Request, failed: bool, tx: &mut Tx) {
        match request {
            Request::Shortcut => {
                self.saving_shortcut = false;
                self.problems.shortcut_not_saved = failed;
            }
            Request::Placement => self.problems.placement_not_saved = failed,
            Request::KeepAudio => {
                self.settings.saving_keep_audio = false;
                self.settings.keep_audio_not_saved = failed;
            }
        }
        self.refresh(tx);
    }

    /// Takes everything off the screen, waits for what was accepted and releases the profile.
    pub(crate) fn quit(&mut self) -> QuitResponse {
        self.quitting = true;
        // The sign in the menu bar stays until every input has closed.
        let _status = self.native.take().map(|native| native.status);
        self.app = None;
        if let Some(opening) = self.opening.take() {
            let _ = opening.join();
        }
        self.saver = None;
        if let Some(core) = self.core.take() {
            let (changed, changes) = mpsc::channel();
            self.subscription = Some(core.on_change(move || {
                let _ = changed.send(());
            }));
            core.quit();
            // The core bounds this, also when the disk or a device hangs.
            while !core.state().may_exit && changes.recv().is_ok() {}
        }
        self.subscription = None;
        QuitResponse::Quit
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Request {
    Shortcut,
    KeepAudio,
    Placement,
}
