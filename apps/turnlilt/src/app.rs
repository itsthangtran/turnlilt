//! The state behind every window, and the life of the app.

use std::rc::Rc;
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};

use objc2::MainThreadMarker;
use rune::{App, AppHandle, AppSpec, QuitResponse, Tx, el};
use turnlilt_core::session::NoteId;
use turnlilt_core::{
    Core, CoreError, KeepAudio, PanelEvent, PanelState, Preferences, Presentation, Shortcut, State,
    Subscription,
};

use crate::launch::LaunchOptions;
use crate::messages;
use crate::note_window::NotePane;
use crate::platform::{
    self, HideShortcut, LivePanel, MenuState, Observation, ShortcutStatus, StatusItem,
};
use crate::sample::{SampleAction, SampleMeeting};
use crate::saver::Saver;
use crate::settings::Settings;
use crate::sharing_warning::{self, show_warning};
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
    _keyboard: Observation,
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
        let profile = self.options.profile.clone();
        let opening = thread::Builder::new()
            .name("turnlilt-open".into())
            .spawn(move || {
                let core = Core::open(&profile);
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
        }
        self.core = Some(core);
        self.refresh(tx);
        self.read_note(None);
        if self.options.sample_meeting {
            self.act(SampleAction::StartMeeting, tx);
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
        self.state = Some(state);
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

    fn render(&self) {
        let Some(native) = &self.native else { return };
        if let Some(panel) = &native.panel {
            panel.present(self.panel.presentation);
        }
        let active = native.shortcut.status == ShortcutStatus::Active;
        native.status.render(&MenuState {
            presentation: self.panel.presentation,
            shortcut: native.shortcut.shortcut.filter(|_| active),
            problem: self.problem().as_deref(),
            settings_enabled: self.state.is_some(),
        });
    }

    pub fn run(&mut self, command: Command, tx: &mut Tx) {
        if self.quitting {
            return;
        }
        match command {
            Command::Settings => windows::open(tx, WindowId::Settings),
            Command::Hide => self.panel_event(PanelEvent::Hide, tx),
            Command::Show => self.panel_event(PanelEvent::Show, tx),
            Command::Stop => {
                if self.options.sample_meeting {
                    self.panel_event(self.sample.stop(), tx);
                } else if let Some(core) = &self.core {
                    core.stop_meeting();
                    self.refresh(tx);
                }
            }
            Command::PanelMoved => {
                self.save(Request::Placement, |core, id| core.save_panel_placement(id))
            }
            Command::MenuOpens => {
                if self.shortcut_taken {
                    self.register_shortcut();
                    self.render();
                }
            }
            Command::KeyboardChanged => {
                if let Some(native) = &mut self.native {
                    native.shortcut.keyboard_changed();
                }
                self.register_shortcut();
                self.render();
            }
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
        let (reply, event) = self.sample.act(action, self.panel.presentation);
        let panel = self
            .native
            .as_ref()
            .and_then(|native| native.panel.as_ref());
        if let (Some(panel), Some(reply)) = (panel, reply) {
            panel.show(reply);
        }
        if let Some(event) = event {
            self.panel_event(event, tx);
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
        self.native = None;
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
