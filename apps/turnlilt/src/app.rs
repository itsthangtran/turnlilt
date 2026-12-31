//! The state behind every window, and the life of the app.

use std::rc::Rc;
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use objc2::MainThreadMarker;
use rune::{App, AppHandle, AppSpec, QuitResponse, Tx, WindowHandle, el};
use turnlilt_core::caption::{TranslateSink, TranslationEvent};
use turnlilt_core::notes::Note;
use turnlilt_core::session::{Destination, Generation, Inputs, MeetingSetup, NoteId, Phase};
use turnlilt_core::{
    CaptionStyle, Core, CoreError, KeepAudio, PanelEvent, PanelState, Preferences, Presentation,
    Shortcut, State, Subscription, UserText,
};

use crate::captioner::Captioner;
use crate::capture::{OpenCore, open_core};
use crate::countdown::Countdown;
use crate::launch::{LaunchOptions, Sound};
use crate::library::{Deleting, Library};
use crate::meeting_text::{self, Fix, Shown};
use crate::messages;
use crate::naming::Naming;
use crate::note::Clock;
use crate::note_window::NotePane;
use crate::panel_content::{Content, StyleChange, changed};
use crate::platform::{
    self, HideShortcut, LivePanel, MenuState, Observation, ShortcutStatus, StatusItem, Timer,
};
use crate::sample::{self, SampleAction, SampleMeeting};
use crate::saver::Saver;
use crate::settings::Settings;
use crate::sharing_warning::{self, show_warning};
use crate::switch_question::{self, Leaving};
use crate::windows::{self, WindowId};
use crate::worker::Worker;

/// What the clients show. Lives on the main thread.
pub struct Ui {
    pub options: LaunchOptions,
    pub core: Option<OpenCore>,
    /// The newest state of the core.
    pub state: Option<Arc<State>>,
    pub panel: PanelState,
    /// The shortcut is saved but another app or macOS has it.
    pub shortcut_taken: bool,
    /// A shortcut change waits for the core.
    pub saving_shortcut: bool,
    pub settings: Settings,
    pub(crate) settings_window: Option<WindowHandle>,
    pub note: NotePane,
    pub(crate) note_window: Option<WindowHandle>,
    /// The note window shows the sidebar of the Library.
    pub note_sidebar: bool,
    pub library: Library,
    pub(crate) library_window: Option<WindowHandle>,
    /// The name that is being typed.
    pub naming: Option<Naming>,
    /// What gets the keyboard in this window, by its key.
    pub next_focus: Option<(WindowId, String)>,
    /// The question before something is deleted.
    pub deleting: Option<Deleting>,
    /// The meeting that runs, and whether its audio is kept. A later change of the setting does not
    /// count for it.
    keeps: (Generation, bool),
    /// The question about sharing that is on the screen.
    pub warning: Option<sharing_warning::Open>,
    pub(crate) problems: Problems,
    /// Set once Quit was chosen. Nothing new is accepted from then on.
    quitting: bool,
    subscription: Option<Subscription>,
    pub(crate) saver: Option<Saver>,
    /// Lists, opens and finds notes, so that no save waits for a search.
    pub(crate) reader: Option<Saver>,
    /// The Vietnamese that the core stored last.
    translations: u64,
    opening: Option<Worker>,
    pub captioner: Captioner,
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
    /// Returns whether macOS opened the page. Tests answer for macOS.
    pub open_settings_page: fn(Fix) -> bool,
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
    /// Changes or clears the caption.
    captions: Option<Timer>,
    /// Renders when a line of the menu or the panel changes although the state does not.
    line: Option<Timer>,
    /// Opens the menu again.
    menu_opens: Option<Timer>,
    _keyboard: Observation,
    _sleep: Option<[Observation; 2]>,
}

/// Only the first one present is shown.
#[derive(Debug, Default)]
pub(crate) struct Problems {
    pub profile: Option<&'static str>,
    /// The launch gave the app nothing to record.
    pub no_inputs: bool,
    pub shortcut_not_saved: bool,
    pub placement_not_saved: bool,
    pub captions_not_saved: bool,
    pub shortcut_taken: Option<Shortcut>,
}

impl Problems {
    fn first(&self) -> Option<String> {
        self.profile
            .or(self.no_inputs.then_some(messages::NO_INPUTS))
            .or(self
                .shortcut_not_saved
                .then_some(messages::SHORTCUT_NOT_SAVED))
            .or(self
                .placement_not_saved
                .then_some(messages::PLACEMENT_NOT_SAVED))
            .or(self
                .captions_not_saved
                .then_some(messages::CAPTIONS_NOT_SAVED))
            .map(str::to_owned)
            .or_else(|| self.shortcut_taken.map(messages::shortcut_taken))
    }

    /// For Settings, where the captions have a row of their own.
    pub fn beside_captions(&self) -> Option<String> {
        let captions_not_saved = false;
        Self {
            captions_not_saved,
            ..*self
        }
        .first()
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
    /// A button in the panel changes how the captions look.
    ChangeStyle(StyleChange),
    /// Opens the page of System Settings that can remove the problem.
    Fix,
    /// The user has read the state of the meeting with this revision.
    Dismiss(u64),
    AskToSwitch,
    KeepRecording,
    /// Opens the live or the newest note.
    OpenNote,
    OpenLibrary,
    /// The user came to the panel or left it.
    Attention,
    /// Another minute was recorded, or this Mac has played nothing for a minute.
    LineDue,
    /// The caption changes or leaves by itself.
    CaptionsDue,
    /// The saved meeting showed for long enough.
    CountdownOver,
    /// The user put the panel somewhere else.
    PanelMoved,
    /// The user opened the menu on the screen.
    MenuOpens,
    /// The same letter can be on another key now.
    KeyboardChanged,
    MenuCloses,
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
        .args([]); // Rune has flags of its own. The command line is Turnlilt's.
    let app = quits(app);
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

/// Command-Q, the menu, the Dock and logout ask first. Rune can also end the app without asking.
pub(crate) fn quits(app: App<Ui>) -> App<Ui> {
    app.on_quit_request(|ui, _| ui.quit()).on_quit(|ui, _| {
        ui.quit();
    })
}

/// Sends a command to the state. AppKit calls back on the main thread, where the state may be in
/// use, so the command runs in the next turn of the event loop.
fn sender(app: &AppHandle<Ui>) -> impl Fn(Command) + Clone + 'static {
    let app = app.clone();
    move |command| app.update(move |ui, tx| ui.run(command, tx))
}

/// The shortcut only ever hides, so that a press by mistake shows nothing to the call.
pub fn hide_shortcut(main: MainThreadMarker, run: impl Fn(Command) + 'static) -> HideShortcut {
    HideShortcut::new(main, move || run(Command::Hide))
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
            shortcut: hide_shortcut(main, hide),
            timer: None,
            captions: None,
            line: None,
            menu_opens: None,
            _sleep: None,
            _keyboard: platform::observe_keyboard(main, move || keyboard(Command::KeyboardChanged)),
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
            settings_window: None,
            note: NotePane::default(),
            note_window: None,
            note_sidebar: false,
            library: Library::default(),
            library_window: None,
            naming: None,
            next_focus: None,
            deleting: None,
            keeps: (Generation(0), false),
            warning: None,
            problems: Problems::default(),
            quitting: false,
            subscription: None,
            saver: None,
            reader: None,
            translations: 0,
            opening: None,
            captioner: Captioner::default(),
            countdown: Countdown::default(),
            refused: None,
            leaving: None,
            questions: 0,
            sample: SampleMeeting::default(),
            app: None,
            keyboard_navigation: platform::keyboard_navigation,
            open_settings_page: platform::open_settings_page,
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
        let outages = self.sample.outages.clone();
        let opening = Worker::spawn("turnlilt-open", move || {
            let core = open_core(&options, outages);
            app.update(move |ui, tx| ui.opened(core, tx));
        });
        match opening {
            Ok(opening) => self.opening = Some(opening),
            Err(_) => self.fail(messages::UNEXPECTED),
        }
    }

    /// Whether the running meeting keeps its audio.
    pub(crate) const fn keeps_audio(&self) -> bool {
        self.keeps.1
    }

    pub fn opened(&mut self, core: Result<OpenCore, CoreError>, tx: &mut Tx) {
        self.opening = None;
        if self.quitting {
            return;
        }
        let core = match core {
            Ok(core) => core,
            Err(error) => return self.fail(messages::profile_problem(&error)),
        };
        let workers = [Saver::new(core.share()), Saver::new(core.share())];
        let [Ok(saver), Ok(reader)] = workers else {
            return self.fail(messages::UNEXPECTED);
        };
        (self.saver, self.reader) = (Some(saver), Some(reader));
        self.captioner = Captioner::new(core.translator());
        if let Some(app) = self.app.clone() {
            // Subscribed first, so that no change is missed.
            self.subscription = Some(core.on_change(move || app.update(Self::refresh)));
        }
        if let Some(native) = &mut self.native {
            let run = Rc::new(sender(&native.app));
            native.panel = Some(LivePanel::new(native.main, core.share(), run));
            if self.options.is_sample() {
                native.status.add_sample();
            }
            // Straight to the core, because the Mac sleeps when these have returned.
            let (sleeps, wakes) = (core.share(), core.share());
            let observations =
                platform::observe_sleep(move || sleeps.sleeping(), move || wakes.woke());
            native._sleep = Some(observations);
        }
        self.core = Some(core);
        self.refresh(tx);
        self.read_note(None);
        // A launch that cannot record needs no captions either.
        if self.options.sound == Sound::Real
            && let Some(state) = &self.state
        {
            let app = self.app.clone();
            self.captioner.warm_up(state, || Self::translations(app));
        }
        if self.options.is_sample() {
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
        if self.keeps.0 != state.meeting.generation {
            let keeps = state.preferences.keep_audio != KeepAudio::Off;
            self.keeps = (state.meeting.generation, keeps);
        }
        let ended = self.note.follow(&state);
        let app = self.app.clone();
        let sink = || Self::translations(app);
        self.captioner.follow(&state, sink, Instant::now());
        self.keep_translations();
        self.state = Some(state);
        switch_question::follow(self);
        if ended.is_some() {
            self.read_note(ended);
        }
        self.follow_library(tx);
        self.follow_translations(tx);
        show_warning(self, self.panel.warning, tx);
        self.register_shortcut();
        self.render();
    }

    /// Brings what the translator says to the main thread.
    fn translations(app: Option<AppHandle<Self>>) -> TranslateSink {
        Box::new(move |event| {
            if let Some(app) = &app {
                app.update(move |ui, _| ui.translated(event));
            }
        })
    }

    /// Gives what became whole on the screen to the note.
    fn keep_translations(&mut self) {
        let whole = self.captioner.take_whole();
        if let Some(core) = &self.core {
            core.keep_translations(whole);
        }
    }

    /// The words of the meeting that just ended are stored now, also the last ones.
    fn finish_translations(&mut self, note: &Result<Option<Note>, CoreError>) {
        let state = self.state.clone();
        let outcome = state
            .as_ref()
            .and_then(|state| state.meeting.outcome.as_ref());
        let Some(outcome) = outcome else { return };
        let words = match note {
            Ok(Some(note)) if note.summary.id == outcome.saved.note => {
                let mut sessions = note.summary.sessions.iter();
                let index = sessions.position(|it| it.id == outcome.saved.session);
                index.and_then(|index| note.transcripts.get(index))
            }
            Ok(_) => return,
            Err(_) => None,
        };
        self.captioner
            .finish(outcome.generation, words, Instant::now());
        self.keep_translations();
    }

    fn translated(&mut self, event: TranslationEvent) {
        self.captioner.hear(event, Instant::now());
        self.keep_translations();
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
        let sample = self.options.is_sample();
        let next = sample.then(|| self.next_meeting().setup.title);
        let Some(native) = &mut self.native else {
            return;
        };
        let presentation = self.panel.presentation;
        let revision = self
            .state
            .as_ref()
            .map_or(0, |state| state.meeting.revision);
        let shown = self.state.as_ref().map(|state| {
            let visible = presentation == Presentation::Visible;
            let now = SystemTime::now();
            meeting_text::shown(state, self.keeps.1, visible, &Clock::system(), now)
        });
        let Shown { menu, glyph, panel } = shown.unwrap_or_default();
        if let (Some(view), Some(state)) = (&native.panel, &self.state) {
            let now = Instant::now();
            let (captions, due) = self.captioner.view(presentation, now);
            native.captions = due.map(|due| {
                let run = sender(&native.app);
                let left = due.saturating_duration_since(now);
                Timer::after(native.main, left, move || run(Command::CaptionsDue))
            });
            let content = Content::new(captions, state.preferences.captions, panel);
            view.render(presentation, content, revision);
        }
        let earlier = self.state.as_deref().map(meeting_text::earlier);
        let refused = self.refused.filter(|page| menu.fix == Some(*page));
        let active = native.shortcut.status == ShortcutStatus::Active;
        native.status.render(&MenuState {
            meeting: &menu,
            revision,
            glyph: &glyph,
            next: next.as_ref().map(UserText::as_str),
            has_note: self.note.has_note(),
            earlier: &earlier.unwrap_or_default(),
            presentation,
            shortcut: native.shortcut.shortcut.filter(|_| active),
            fix_path: refused.map(Fix::path),
            problem: problem.as_deref(),
            is_open: self.state.is_some(),
        });
        self.count_down();
        self.wait_for_line();
    }

    /// The menu says how many minutes a meeting records, also while nobody speaks. The core publishes
    /// silence at once, and it is worth a word only when it lasts.
    fn wait_for_line(&mut self) {
        let left = self.state.as_ref().and_then(|state| {
            let now = SystemTime::now();
            let minute = meeting_text::until_next_minute(&state.meeting, now);
            let silence = meeting_text::until_silence(&state.meeting, now);
            minute.into_iter().chain(silence).min()
        });
        if let Some(native) = &mut self.native {
            native.line = left.map(|left| {
                let run = sender(&native.app);
                Timer::after(native.main, left, move || run(Command::LineDue))
            });
        }
    }

    /// Counts the time in which the panel says that a meeting was saved and the user does nothing
    /// with it. The menu says it instead while the panel is hidden.
    fn count_down(&mut self) {
        let Some(native) = &mut self.native else {
            return;
        };
        let meeting = self.state.as_ref().map(|state| &state.meeting);
        let saved = meeting.filter(|meeting| {
            let outcome = meeting.outcome.as_ref();
            meeting.phase == Phase::Idle
                && meeting.problem.is_none()
                && outcome.is_some_and(meeting_text::is_complete)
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
        if (self.open_settings_page)(page) {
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
            Command::Settings => windows::open(self, tx, WindowId::Settings),
            Command::Hide => self.panel_event(PanelEvent::Hide, tx),
            Command::Show => self.panel_event(PanelEvent::Show, tx),
            Command::Stop => self.meeting(tx, Core::stop_meeting),
            Command::ChangeStyle(change) => {
                let saved = self.preferences().map(|saved| saved.captions);
                if let Some(style) = self.settings.saving_captions.or(saved) {
                    self.set_captions(changed(style, change));
                }
            }
            Command::PanelMoved => self.save(Request::Placement, Core::save_panel_placement),
            Command::MenuOpens => {
                if self.shortcut_taken {
                    self.register_shortcut();
                }
                if let Some(core) = &self.core {
                    core.meeting_offered(); // the menu has Start
                }
            }
            Command::MenuCloses => {
                if let Some(core) = &self.core {
                    core.offer_ended();
                }
                self.render(); // the menu stood still while it was open
            }
            Command::KeyboardChanged => {
                if let Some(native) = &mut self.native {
                    native.shortcut.keyboard_changed();
                }
                self.register_shortcut();
                self.render();
            }
            Command::Start => {
                let setup = match self.options.sound {
                    Sound::MadeUp => sample::setup(),
                    Sound::Real => MeetingSetup {
                        title: "Meeting".into(), // no calendar knows a better one yet
                        inputs: Inputs::Both,
                    },
                    Sound::None => {
                        self.problems.no_inputs = true;
                        return self.render();
                    }
                };
                self.meeting(tx, |core| core.start_meeting(setup));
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
            Command::OpenNote => {
                self.note.choose(None, None);
                windows::open(self, tx, WindowId::Note);
            }
            Command::OpenLibrary => windows::open(self, tx, WindowId::Library),
            Command::Attention => self.count_down(),
            Command::LineDue | Command::CaptionsDue => self.render(),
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
            SampleAction::BreakTranscript => self.sample.outages.speech.set(true),
            SampleAction::RepairTranscript => self.sample.outages.speech.set(false),
            SampleAction::BreakTranslation => self.sample.outages.translation.set(true),
            SampleAction::RepairTranslation => self.sample.outages.translation.set(false),
        }
    }

    /// Saves the shortcut, or turns it off. One change at a time.
    pub fn set_hide_shortcut(&mut self, shortcut: Option<Shortcut>) {
        if !self.saving_shortcut && self.state.is_some() {
            self.saving_shortcut = true;
            self.save(Request::Shortcut, move |core| {
                core.set_hide_shortcut(shortcut)
            });
        }
    }

    /// Saves how long new recordings keep their audio. One change at a time.
    pub fn set_keep_audio(&mut self, keep_audio: KeepAudio) {
        if !self.settings.saving_keep_audio && self.state.is_some() {
            self.settings.saving_keep_audio = true;
            self.save(Request::KeepAudio, move |core| {
                core.set_keep_audio(keep_audio)
            });
        }
    }

    /// Saves how the captions look. One change at a time, and the newest one follows.
    pub fn set_captions(&mut self, captions: CaptionStyle) {
        if self.state.is_some() && self.settings.saving_captions.replace(captions).is_none() {
            self.save(Request::Captions, move |core| core.set_captions(captions));
        }
    }

    /// Reads the notes in the window again once more Vietnamese is stored.
    fn follow_translations(&mut self, tx: &mut Tx) {
        let stored = self.state.as_ref().map_or(0, |it| it.translations_revision);
        if std::mem::replace(&mut self.translations, stored) == stored {
            return;
        }
        if let Some(newest) = self.note.newest() {
            self.read_note(Some(newest));
        }
        self.read_chosen(tx);
    }

    /// Reads this note for the note window, or the newest one.
    pub(crate) fn read_note(&self, note: Option<NoteId>) {
        let (Some(reader), Some(app)) = (&self.reader, self.app.clone()) else {
            return;
        };
        let read = move |core: &Core| match note {
            Some(note) => core.note(&note).map(Some),
            None => core.notes().and_then(|notes| {
                let newest = notes.first();
                newest.map(|note| core.note(&note.id)).transpose()
            }),
        };
        reader.save(read, move |note| {
            app.update(move |ui, _| {
                ui.finish_translations(&note);
                ui.note.opened(note);
                ui.render(); // the menu has Open Note
            });
        });
    }

    fn save(
        &self,
        request: Request,
        save: impl FnOnce(&Core) -> Result<Preferences, CoreError> + Send + 'static,
    ) {
        let (Some(saver), Some(app)) = (&self.saver, self.app.clone()) else {
            return;
        };
        saver.save(save, move |result| {
            app.update(move |ui, tx| ui.saved(request, result.is_err(), tx));
        });
    }

    pub fn saved(&mut self, request: Request, failed: bool, tx: &mut Tx) {
        let mut wanted = None;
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
            Request::Captions => {
                wanted = self.settings.saving_captions.take();
                self.problems.captions_not_saved = failed;
            }
        }
        self.refresh(tx);
        let saved = self.preferences().map(|it| it.captions);
        if let Some(wanted) = wanted.filter(|it| !failed && Some(*it) != saved) {
            self.set_captions(wanted);
        }
    }

    /// Takes everything off the screen, waits for what was accepted and releases the profile. Does
    /// nothing the second time.
    pub fn quit(&mut self) -> QuitResponse {
        self.quitting = true;
        // The sign in the menu bar stays until every input has closed.
        let _status = self.native.take().map(|native| native.status);
        platform::take_windows_off();
        self.app = None;
        // First, so that a save that hangs keeps no input open.
        if let Some(core) = &self.core {
            core.quit();
        }
        self.captioner.release();
        if let Some(opening) = self.opening.take() {
            opening.finish();
        }
        (self.saver, self.reader) = (None, None);
        self.core = None;
        self.subscription = None;
        QuitResponse::Quit
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Request {
    Shortcut,
    KeepAudio,
    Captions,
    Placement,
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
