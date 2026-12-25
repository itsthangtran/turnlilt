//! The state behind every window, and the life of the app.

use std::sync::Arc;
use std::thread;

use rune::{App, AppHandle, AppSpec, QuitResponse, Tx, el};
use turnlilt_core::{Core, CoreError, Preferences, PreferencesObserver, Subscription};

use crate::launch::LaunchOptions;
use crate::messages;
//N use crate::note_window::NotePane;
use crate::platform::StatusItem;
use crate::saves::Saves;
use crate::settings::Settings;
use crate::sharing_warning;
use crate::windows::{self, WindowId};

/// What the clients show. Lives on the main thread.
pub struct Ui {
    pub options: LaunchOptions,
    pub core: Option<Arc<Core>>,
    /// The newest committed preferences.
    pub preferences: Option<Preferences>,
    /// Why the profile cannot be used.
    pub problem: Option<&'static str>,
    pub settings: Settings,
    //N     pub note: NotePane,
    /// Present while the core is.
    pub saves: Option<Saves>,
    /// Another app or macOS itself uses the saved shortcut.
    pub shortcut_taken: bool,
    /// The question about sharing that is on the screen.
    pub warning: Option<sharing_warning::Open>,
    /// Set once Quit was chosen. Nothing new is accepted from then on.
    quitting: bool,
    subscription: Option<Subscription>,
    /// Absent in tests, which have no menu bar.
    status: Option<StatusItem>,
}

/// Chosen in the menu bar menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Settings,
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
        .args([]) // Rune has flags of its own. The command line is Turnlilt's.
        .on_quit_request(|ui, _| ui.quit());
    let handle = app.handle();
    let commands = handle.clone();
    let app = app.init({
        let options = options.clone();
        move || Ui {
            status: Some(StatusItem::new(move |command| {
                commands.update(move |ui, tx| ui.run(command, tx));
            })),
            ..Ui::new(options)
        }
    });
    let opening = handle.clone();
    let opener = thread::Builder::new()
        .name("turnlilt-open".into())
        .spawn(move || {
            let core = Core::open(&options.profile);
            opening
                .clone()
                .update(move |ui, _| ui.opened(core, opening));
        });
    if opener.is_err() {
        handle.update(|ui, _| ui.fail(messages::REQUEST_FAILED));
    }
    app.run();
}

impl Ui {
    /// Before the profile is open.
    pub fn new(options: LaunchOptions) -> Self {
        Self {
            options,
            core: None,
            preferences: None,
            problem: None,
            settings: Settings::default(),
            //N             note: NotePane::default(),
            saves: None,
            shortcut_taken: false,
            warning: None,
            quitting: false,
            subscription: None,
            status: None,
        }
    }

    fn opened(&mut self, core: Result<Core, CoreError>, app: AppHandle<Self>) {
        if self.quitting {
            return;
        }
        let answers = app.clone();
        let read = core.and_then(|core| {
            // Subscribed first, so that no change is missed. An older state never replaces a newer one.
            let subscription = core.subscribe(Arc::new(Observer(app)));
            core.preferences()
                .map(|preferences| (core, subscription, preferences))
        });
        match read {
            Ok((core, subscription, preferences)) => {
                let core = Arc::new(core);
                let saves = Saves::start(Arc::clone(&core), move |change, result| {
                    answers.update(move |ui, _| ui.saved(change, result));
                });
                let Ok(saves) = saves else {
                    return self.fail(messages::REQUEST_FAILED);
                };
                self.core = Some(core);
                self.saves = Some(saves);
                self.subscription = Some(subscription);
                self.changed(preferences);
                if let Some(status) = &self.status {
                    status.set_usable(true);
                }
            }
            Err(error) => self.fail(messages::profile_problem(&error)),
        }
    }

    fn fail(&mut self, problem: &'static str) {
        self.problem = Some(problem);
        if let Some(status) = &self.status {
            status.set_problem(Some(problem));
        }
    }

    pub fn changed(&mut self, preferences: Preferences) {
        let shown = self.preferences.as_ref().map(|shown| shown.revision);
        if shown.is_none_or(|shown| preferences.revision > shown) {
            self.preferences = Some(preferences);
        }
    }

    fn run(&mut self, command: Command, tx: &mut Tx) {
        if self.quitting {
            return;
        }
        match command {
            Command::Settings => windows::open(tx, WindowId::Settings),
        }
    }

    /// Releases the profile before the process ends.
    fn quit(&mut self) -> QuitResponse {
        self.quitting = true;
        self.saves = None; // first, because it still saves what was accepted
        self.subscription = None;
        self.core = None;
        QuitResponse::Quit
    }
}

struct Observer(AppHandle<Ui>);

impl PreferencesObserver for Observer {
    fn preferences_changed(&self, preferences: Preferences) {
        self.0.update(move |ui, _| ui.changed(preferences));
    }
}
