//! The state behind every window, and the life of the app.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use objc2::MainThreadMarker;
use rune::{App, AppHandle, AppSpec, QuitResponse, Tx, WindowHandle, el};
use turnlilt_core::answers::{AnswerEvent, AnswerSink};
use turnlilt_core::caption::{TranslateSink, TranslationEvent};
use turnlilt_core::captions::CaptionId;
use turnlilt_core::notes::{Note, ProjectId};
use turnlilt_core::session::{Destination, Generation, Inputs, MeetingSetup, NoteId, Phase};
use turnlilt_core::{
    CaptionStyle, Core, CoreError, KeepAudio, PanelEvent, PanelState, Preferences, Presentation,
    Shortcut, State, Subscription, UserText,
};

use crate::announce::Unsaid;
use crate::answers::{self, Answering, Outside};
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
use crate::panel_content::{AnswerAction, Content};
use crate::platform::{
    self, HideShortcut, LivePanel, MenuState, Observation, ShortcutStatus, StatusItem, Timer,
};
use crate::project_choice::ProjectChoice;
use crate::sample::{self, SampleAction, SampleMeeting};
use crate::saver::Saver;
use crate::screen_share::{ASK_EVERY, ENDS_AFTER, ScreenShare};
use crate::settings::{Settings, has_claude_code};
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
    /// What VoiceOver says next.
    pub unsaid: Option<Unsaid>,
    /// The question before something is deleted.
    pub deleting: Option<Deleting>,
    keeps: (Generation, bool),
    /// The question about sharing that is on the screen.
    pub warning: Option<sharing_warning::Open>,
    pub(crate) problems: Problems,
    quitting: bool,
    subscription: Option<Subscription>,
    pub(crate) saver: Option<Saver>,
    pub(crate) reader: Option<Saver>,
    translations: u64,
    opening: Option<Worker>,
    pub captioner: Captioner,
    pub answering: Answering,
    projects: Arc<ProjectChoice>,
    countdown: Countdown,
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
    /// Whether the screen is shared or recorded now, if macOS can say. Tests answer for macOS.
    pub is_screen_captured: fn() -> Option<bool>,
    /// Puts text on the clipboard. Tests have one of their own.
    pub copy_text: fn(&str),
    /// Shows a file of a project in the Finder, if it is there. Tests answer for the Finder.
    pub show_in_finder: fn(&Path, &Path) -> bool,
    /// Whether the program of Claude Code is on this Mac. Tests answer for the disk.
    pub has_claude_code: fn() -> bool,
    share: ScreenShare,
    is_captured: bool,
    native: Option<Native>,
}

const TITLE_WITHOUT_A_CALENDAR: &str = "Meeting";

struct Native {
    app: AppHandle<Ui>,
    main: MainThreadMarker,
    status: StatusItem,
    panel: Option<LivePanel>,
    shortcut: HideShortcut,
    countdown_timer: Option<Timer>,
    caption_timer: Option<Timer>,
    line_timer: Option<Timer>,
    answer_timer: Option<Timer>,
    share_timer: Option<Timer>,
    menu_timer: Option<Timer>,
    _keyboard: Observation,
    _sleep: Option<[Observation; 2]>,
}

#[derive(Debug, Default)]
pub(crate) struct Problems {
    pub profile: Option<&'static str>,
    /// The launch gave the app nothing to record.
    pub no_inputs: bool,
    pub shortcut_not_saved: bool,
    pub placement_not_saved: bool,
    pub project_not_chosen: bool,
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
                .project_not_chosen
                .then_some(messages::PROJECT_NOT_CHANGED))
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
    /// Answers and new meetings use this project, and so does the meeting that records.
    ChooseProject(Option<ProjectId>),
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
    /// Time to ask whether the screen is shared.
    ShareDue,
    /// The caption changes or leaves by itself.
    CaptionsDue,
    /// The user wants an answer to this sentence.
    FindAnswer(CaptionId),
    /// A button in the card of the answer.
    Answer(AnswerAction),
    /// Another second of looking for an answer went by.
    AnswerDue,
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
        // Forced by macOS: Command-W and the editing keys need a menu that has them.
        .standard_menus()
        // Forced by Rune: it reads flags of its own, and the command line is Turnlilt's.
        .args([]);
    let app = quits(app);
    let handle = app.handle();
    let app = app.init({
        let handle = handle.clone();
        move || {
            let mut ui = Ui::new(options);
            ui.native = Some(Native::new(handle.clone()));
            ui.app = Some(handle.clone());
            ui.open_in_background(handle);
            ui
        }
    });
    app.run();
}

pub(crate) fn quits(app: App<Ui>) -> App<Ui> {
    app.on_quit_request(|ui, _| ui.quit()).on_quit(|ui, _| {
        ui.quit();
    })
}

// Forced by AppKit: it calls back while the state may be in use, so a command waits for the next
// turn of the event loop.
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
            countdown_timer: None,
            caption_timer: None,
            line_timer: None,
            answer_timer: None,
            share_timer: None,
            menu_timer: None,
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
            unsaid: None,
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
            answering: Answering::default(),
            projects: Arc::default(),
            countdown: Countdown::default(),
            refused: None,
            leaving: None,
            questions: 0,
            sample: SampleMeeting::default(),
            app: None,
            keyboard_navigation: platform::keyboard_navigation,
            open_settings_page: platform::open_settings_page,
            is_screen_captured: platform::is_screen_captured,
            copy_text: platform::copy_text,
            show_in_finder: platform::show_in_finder,
            has_claude_code,
            share: ScreenShare::default(),
            is_captured: false,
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

    fn open_in_background(&mut self, app: AppHandle<Self>) {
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
        self.answering = Answering::new(core.answerer());
        if let Some(native) = &mut self.native {
            let run = Rc::new(sender(&native.app));
            native.panel = Some(LivePanel::new(native.main, core.share(), run));
            if self.options.is_sample() {
                native.status.add_sample();
            }
            let (sleeps, wakes) = (core.share(), core.share());
            let observations =
                platform::observe_sleep(move || sleeps.sleeping(), move || wakes.woke());
            native._sleep = Some(observations);
        }
        self.subscribe_then_show(core, tx);
        self.read_note(None);
        let can_record = self.options.sound == Sound::Real;
        if can_record && let Some(state) = &self.state {
            let app = self.app.clone();
            self.captioner
                .warm_up(state, || Self::translations_to_main_thread(app));
        }
        if self.options.is_sample() {
            self.run(Command::Start, tx);
        }
    }

    fn subscribe_then_show(&mut self, core: OpenCore, tx: &mut Tx) {
        if let Some(app) = self.app.clone() {
            self.subscription = Some(core.on_change(move || app.update(Self::refresh)));
        }
        self.core = Some(core);
        self.refresh(tx);
    }

    fn fail(&mut self, problem: &'static str) {
        self.problems.profile = Some(problem);
        self.render();
    }

    /// Shows the newest state of the core.
    pub fn refresh(&mut self, tx: &mut Tx) {
        self.follow_share();
        let Some(core) = &self.core else { return };
        let state = core.state();
        self.panel = state.panel;
        if self.keeps.0 != state.meeting.generation {
            let keeps = state.preferences.keep_audio != KeepAudio::Off;
            self.keeps = (state.meeting.generation, keeps);
        }
        let ended = self.note.follow(&state);
        let app = self.app.clone();
        let sink = || Self::translations_to_main_thread(app);
        self.captioner.follow(&state, sink, Instant::now());
        self.follow_answers(&state);
        if !self.projects.is_of(&state.preferences.answers) {
            self.projects = Arc::new(ProjectChoice::new(&state.preferences.answers));
        }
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
        self.wait_for_share();
    }

    fn translations_to_main_thread(app: Option<AppHandle<Self>>) -> TranslateSink {
        Box::new(move |event| {
            if let Some(app) = &app {
                app.update(move |ui, _| ui.translated(event));
            }
        })
    }

    fn answers_to_main_thread(app: Option<AppHandle<Self>>) -> AnswerSink {
        Box::new(move |event| {
            if let Some(app) = &app {
                app.update(move |ui, _| ui.answered(event));
            }
        })
    }

    pub(crate) fn follow_answers(&mut self, state: &State) {
        let app = self.app.clone();
        let sink = || Self::answers_to_main_thread(app);
        self.answering.follow(state, sink);
    }

    pub(crate) fn answered(&mut self, event: AnswerEvent) {
        self.answering.hear(event);
        self.render();
    }

    fn find_answer(&mut self, sentence: CaptionId) {
        let Some(core) = &self.core else { return };
        let state = core.state();
        self.follow_answers(&state);
        let generation = |it: &State| it.meeting.generation;
        let is_of_this_meeting = self.state.as_deref().map(generation) == Some(generation(&state));
        let now = Instant::now();
        let captions = self.captioner.view(self.panel.presentation, now).0;
        let caption = answers::caption(&captions.sentences, sentence);
        if let Some(caption) = caption.filter(|_| is_of_this_meeting) {
            self.answering.find(caption, &state, now);
        }
        self.render();
    }

    fn press_answer(&mut self, action: AnswerAction) {
        match self.answering.press(action) {
            Some(Outside::Copy(text)) => (self.copy_text)(text.as_str()),
            Some(Outside::ShowFile { folder, file }) if !(self.show_in_finder)(&folder, &file) => {
                self.answering.source_is_missing();
            }
            _ => {}
        }
        self.render();
    }

    fn keep_translations(&mut self) {
        let whole = self.captioner.take_whole();
        if let Some(core) = &self.core {
            core.keep_translations(whole);
        }
    }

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

    pub(crate) fn render(&mut self) {
        let problem = self.problem();
        let sample = self.options.is_sample();
        let next = sample.then(|| self.next_meeting().setup.title);
        let is_shared = self.is_shared();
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
            native.caption_timer = due.map(|due| {
                let run = sender(&native.app);
                let left = due.saturating_duration_since(now);
                Timer::after(native.main, left, move || run(Command::CaptionsDue))
            });
            let content = Content {
                answer: self.answering.card(now),
                projects: Arc::clone(&self.projects),
                ..Content::new(captions, state.preferences.captions, panel)
            };
            let next = self.answering.until_next_second(now);
            native.answer_timer = next.map(|left| {
                let run = sender(&native.app);
                Timer::after(native.main, left, move || run(Command::AnswerDue))
            });
            let message = content.spoken().to_owned();
            if view.render(presentation, content, revision) {
                self.note.panel_said(message);
            }
        }
        let earlier = self.state.as_deref().map(meeting_text::earlier);
        let refused = self.refused.filter(|page| menu.fix == Some(*page));
        let active = native.shortcut.status == ShortcutStatus::Active;
        native.status.render(&MenuState {
            meeting: &menu,
            revision,
            glyph: &glyph,
            next: next.as_ref().map(UserText::as_str),
            projects: &self.projects,
            has_note: self.note.has_note(),
            earlier: &earlier.unwrap_or_default(),
            presentation,
            is_shared,
            shortcut: native.shortcut.shortcut.filter(|_| active),
            fix_path: refused.map(Fix::path),
            problem: problem.as_deref(),
            is_open: self.state.is_some(),
        });
        self.count_down();
        self.wait_for_line();
    }

    fn wait_for_line(&mut self) {
        let left = self.state.as_ref().and_then(|state| {
            let now = SystemTime::now();
            let minute = meeting_text::until_next_minute(&state.meeting, now);
            let silence = meeting_text::until_silence(&state.meeting, now);
            minute.into_iter().chain(silence).min()
        });
        if let Some(native) = &mut self.native {
            native.line_timer = left.map(|left| {
                let run = sender(&native.app);
                Timer::after(native.main, left, move || run(Command::LineDue))
            });
        }
    }

    fn follow_share(&mut self) -> bool {
        let captured = (self.is_screen_captured)() == Some(true);
        let changed = std::mem::replace(&mut self.is_captured, captured) != captured;
        let Some(core) = &self.core else {
            return changed;
        };
        let hides = self
            .preferences()
            .is_none_or(|it| it.captions.hides_while_shared);
        let captured = hides && captured;
        let ends_after = match self.panel.presentation {
            Presentation::NoMeeting => Duration::ZERO,
            _ => ENDS_AFTER,
        };
        let core = core.share();
        let events = self.share.follow(captured, ends_after, Instant::now());
        let is_new = changed || !events.is_empty();
        for event in events {
            core.panel_event(event);
        }
        is_new
    }

    /// Others may see the screen now, whether or not the captions are hidden for it.
    pub fn is_shared(&self) -> bool {
        self.is_captured || self.sample.is_sharing()
    }

    fn wait_for_share(&mut self) {
        let in_meeting = self.panel.presentation != Presentation::NoMeeting;
        let Some(native) = &mut self.native else {
            return;
        };
        if !in_meeting {
            native.share_timer = None;
        } else if native.share_timer.is_none() {
            let run = sender(&native.app);
            let ask = move || run(Command::ShareDue);
            native.share_timer = Some(Timer::after(native.main, ASK_EVERY, ask));
        }
    }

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
        native.countdown_timer = left.map(|left| {
            let run = sender(&native.app);
            Timer::after(native.main, left, move || run(Command::CountdownOver))
        });
    }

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
            native.menu_timer = Some(native.status.open_again());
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
            Command::PanelMoved => self.save(Request::Placement, Core::save_panel_placement),
            Command::MenuOpens => {
                if self.shortcut_taken {
                    self.register_shortcut();
                }
                if let Some(core) = &self.core {
                    core.meeting_offered();
                }
                if self.follow_share() {
                    self.refresh(tx);
                }
            }
            Command::MenuCloses => {
                if let Some(core) = &self.core {
                    core.offer_ended();
                }
                self.render();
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
                        title: TITLE_WITHOUT_A_CALENDAR.into(),
                        inputs: Inputs::Both,
                    },
                    Sound::None => {
                        self.problems.no_inputs = true;
                        return self.render();
                    }
                };
                self.meeting(tx, |core| core.start_meeting(setup));
            }
            Command::ChooseProject(project) => self.choose_project(project, tx),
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
            Command::LineDue | Command::CaptionsDue | Command::AnswerDue => self.render(),
            Command::FindAnswer(sentence) => self.find_answer(sentence),
            Command::Answer(action) => self.press_answer(action),
            Command::ShareDue => {
                if let Some(native) = &mut self.native {
                    native.share_timer = None;
                }
                if self.follow_share() {
                    self.refresh(tx);
                }
                self.wait_for_share();
            }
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

    /// Saves how the captions look. One change at a time.
    pub fn set_captions(&mut self, captions: CaptionStyle) {
        if !self.settings.saving_captions && self.state.is_some() {
            self.settings.saving_captions = true;
            self.save(Request::Captions, move |core| core.set_captions(captions));
        }
    }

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
                ui.render();
            });
        });
    }

    pub(crate) fn save(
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
                self.settings.saving_captions = false;
                self.settings.captions_not_saved = failed;
            }
            Request::AnswersOn => {
                self.settings.answers.switch.finished(failed);
                if !failed {
                    self.answering.allow();
                }
            }
            Request::AnswerStyle => self.settings.answers.style.finished(failed),
            Request::Instruction => {}
        }
        self.refresh(tx);
        if matches!(request, Request::Instruction) {
            self.instruction_saved(failed);
        }
    }

    /// Takes everything off the screen, waits for what was accepted and releases the profile. Does
    /// nothing the second time.
    pub fn quit(&mut self) -> QuitResponse {
        self.save_instruction();
        self.quitting = true;
        let _sign_until_the_inputs_close = self.native.take().map(|native| native.status);
        platform::take_windows_off();
        self.app = None;
        self.answering.release();
        if let Some(core) = &self.core {
            core.quit();
        }
        self.captioner.release();
        self.captioner = Captioner::default();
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
    AnswersOn,
    AnswerStyle,
    Instruction,
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
