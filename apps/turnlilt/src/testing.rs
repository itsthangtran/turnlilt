use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, UNIX_EPOCH};

use rune::rune_a11y::{
    A11yTree, BridgeChangeHandler, ChangeFlags, FilterResult, Live as Urgency, NodeRef, Role,
    common_filter,
};
use rune::tooling::HeadlessStepperConfig;
use rune::{App, AppSpec, Cx, El, ElementInfo, Env, HourCycle, Runtime};
use turnlilt_capture_macos::{Report, Script};
use turnlilt_core::audio::CaptureInput;
use turnlilt_core::session::{Phase, Source};
use turnlilt_core::{Core, Platform, State};

use crate::app::{Ui, quits};
use crate::capture::{OpenCore, open_core};
use crate::controls::load_serif;
use crate::launch::{LaunchOptions, Sound};
use crate::note_samples::START;
use crate::sample::{self, Outages};

pub type View = fn(&Ui, &mut Cx<Ui>) -> El;

/// How macOS looks: Light or Dark, with or without Increase Contrast.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub dark: bool,
    pub contrast: bool,
}

pub const LIGHT: Look = Look {
    dark: false,
    contrast: false,
};
pub const LOOKS: [Look; 4] = [
    LIGHT,
    Look {
        dark: true,
        contrast: false,
    },
    Look {
        dark: false,
        contrast: true,
    },
    Look {
        dark: true,
        contrast: true,
    },
];

pub fn ui(profile: &Path) -> Ui {
    let mut ui = Ui::new(LaunchOptions {
        profile: profile.to_owned(),
        sound: Sound::None,
    });
    ui.is_screen_captured = || Some(false);
    ui.has_claude_code = || true;
    ui
}

/// The state of the core that the app shows, to change it.
pub fn state(ui: &mut Ui) -> &mut State {
    Arc::make_mut(ui.state.as_mut().unwrap())
}

/// A window with the preferences of a new profile.
pub fn saved_ui() -> Ui {
    let profile = tempfile::tempdir().unwrap();
    let core = Core::open(profile.path()).unwrap();
    let mut ui = ui(profile.path());
    ui.state = Some(core.state());
    ui
}

/// A core that records made-up sound.
pub fn recording_core(profile: &Path) -> OpenCore {
    let options = LaunchOptions {
        profile: profile.to_owned(),
        sound: Sound::MadeUp,
    };
    record(open_core(&options, Outages::default()).unwrap())
}

fn record(core: OpenCore) -> OpenCore {
    core.start_meeting(sample::destination(None).setup);
    until(&core, |state| state.meeting.phase == Phase::Recording);
    core
}

/// Waits for a state of the core.
pub fn until(core: &Core, reached: impl Fn(&State) -> bool) -> Arc<State> {
    let (changed, changes) = mpsc::channel();
    let _subscription = core.on_change(move || {
        let _ = changed.send(());
    });
    let late_despite_changing_levels = Instant::now() + Duration::from_secs(20);
    loop {
        let state = core.state();
        if reached(&state) {
            return state;
        }
        let left = late_despite_changing_levels.saturating_duration_since(Instant::now());
        changes.recv_timeout(left).expect("the state in time");
    }
}

#[derive(Default)]
struct FirstMeeting(AtomicUsize);

struct NeverAnswers;

impl CaptureInput for NeverAnswers {
    fn look(&mut self) {}

    fn check(&mut self) {}
    fn open(&mut self) {}
    fn close(&mut self) {}
}

impl Platform for FirstMeeting {
    fn input(&self, _: Source, report: Report) -> Box<dyn CaptureInput> {
        if self.0.fetch_add(1, Ordering::Relaxed) < 2 {
            turnlilt_capture_macos::synthetic(Script::default(), report)
        } else {
            Box::new(NeverAnswers)
        }
    }

    fn now(&self) -> u64 {
        turnlilt_capture_macos::now()
    }
}

/// The app, with its own ways out, while [`recording_core`] records.
pub fn recording_app(profile: &Path) -> Runtime<Ui> {
    app(recording_core(profile))
}

/// The same for a core that asks for another meeting without ever getting an answer.
pub fn app_with_a_slow_switch(profile: &Path) -> Runtime<Ui> {
    let core = Core::open_with(profile, Arc::new(FirstMeeting::default()));
    app(record(core.unwrap().into()))
}

pub fn app(core: OpenCore) -> Runtime<Ui> {
    let spec = AppSpec::new("Turnlilt", (100.0, 100.0), saved_ui, |_, _| rune::el());
    let mut app = quits(App::new(spec)).headless_runtime((100.0, 100.0), Env::default());
    app.state.core = Some(core);
    app.frame(0.0);
    app.update(Ui::refresh);
    app
}

pub fn app_with_workers(profile: &Path) -> Runtime<Ui> {
    let spec = AppSpec::new("Turnlilt", (100.0, 100.0), saved_ui, |_, _| rune::el());
    let app = quits(App::new(spec));
    let handle = app.handle();
    let mut app = app.headless_runtime((100.0, 100.0), Env::default());
    let core = Core::open(profile).map(OpenCore::from);
    app.update(|ui, tx| {
        ui.app = Some(handle);
        ui.opened(core, tx);
    });
    app
}

/// Draws until nothing moves. A long list adds its rows over a few frames.
pub fn settle(window: &mut Runtime<Ui>) {
    for _ in 0..4 {
        window.frame(0.0);
        window.settle_all();
    }
    window.frame(0.0);
}

pub fn window(ui: Ui, view: View, size: (f32, f32), look: Look) -> Runtime<Ui> {
    let mut window = Runtime::new(ui, view, size, Env::new(look.dark, 2.0));
    window.set_system_increased_contrast(look.contrast);
    window.set_system_hour_cycle(HourCycle::H24);
    window.update(|_, tx| load_serif(tx));
    settle(&mut window);
    window
}

/// The element with this key, or nothing when it is not drawn.
pub fn element(window: &Runtime<Ui>, key: &str) -> Option<ElementInfo> {
    let mut elements = window.elements().into_iter();
    elements.find(|it| it.key.as_deref() == Some(key))
}

/// The key of the element that has the keyboard.
pub fn focused(window: &Runtime<Ui>) -> Option<String> {
    let mut elements = window.elements().into_iter();
    elements.find(|it| it.focused)?.key
}

/// Every text that the window draws.
pub fn words(window: &Runtime<Ui>) -> Vec<String> {
    let elements = window.elements();
    elements.into_iter().filter_map(|it| it.text).collect()
}

/// Hears what Rune announces in a window, by the rule of Rune itself.
pub struct VoiceOver {
    tree: A11yTree,
}

impl VoiceOver {
    pub fn listen(window: &Runtime<Ui>) -> Self {
        let tree = A11yTree::new(window.accessibility_tree(), true);
        Self { tree }
    }

    pub fn news(&mut self, window: &Runtime<Ui>) -> Vec<LiveNode> {
        self.hears(window).1
    }

    /// Whether the keyboard moved since the last time, and the news. VoiceOver loses news that come
    /// together with a move.
    pub fn hears(&mut self, window: &Runtime<Ui>) -> (bool, Vec<LiveNode>) {
        let mut heard = AnnouncedByRune::default();
        let update = window.accessibility_tree();
        self.tree.apply_update(update, &mut heard);
        let plain = |words: String| words.trim_end_matches(MAKES_THE_SAME_WORDS_NEW).to_owned();
        let news = heard.news.into_iter();
        let news = news.map(|(role, urgency, words)| (role, urgency, plain(words)));
        (heard.focus_moved, news.collect())
    }

    pub fn live_nodes(&self) -> Vec<LiveNode> {
        self.every(live_node)
    }

    /// What VoiceOver and Turnlilt Verify can read as text.
    pub fn static_texts(&self) -> Vec<String> {
        self.every(|node| {
            let is_text =
                node.role() == Role::Label && common_filter(node) == FilterResult::Include;
            node.value().filter(|_| is_text)
        })
    }

    fn every<T>(&self, pick: fn(&NodeRef<'_>) -> Option<T>) -> Vec<T> {
        fn within<T>(node: NodeRef<'_>, pick: fn(&NodeRef<'_>) -> Option<T>) -> Vec<T> {
            let inside = node.children().flat_map(|it| within(it, pick));
            pick(&node).into_iter().chain(inside).collect()
        }
        within(self.tree.root(), pick)
    }
}

const MAKES_THE_SAME_WORDS_NEW: char = '\u{200b}';

pub type LiveNode = (Role, Urgency, String);

fn live_node(node: &NodeRef<'_>) -> Option<LiveNode> {
    let words = if node.label_comes_from_value() {
        node.value()
    } else {
        node.label()
    };
    let is_live = common_filter(node) == FilterResult::Include && node.live() != Urgency::Off;
    words
        .filter(|_| is_live)
        .map(|words| (node.role(), node.live(), words))
}

#[derive(Default)]
struct AnnouncedByRune {
    news: Vec<LiveNode>,
    focus_moved: bool,
}

impl BridgeChangeHandler for AnnouncedByRune {
    fn node_added(&mut self, node: &NodeRef<'_>) {
        self.news.extend(live_node(node));
    }

    fn node_updated(&mut self, old: &NodeRef<'_>, new: &NodeRef<'_>, _: ChangeFlags) {
        let now = live_node(new);
        if now != live_node(old) {
            self.news.extend(now);
        }
    }

    fn focus_moved(&mut self, _: Option<&NodeRef<'_>>, _: Option<&NodeRef<'_>>) {
        self.focus_moved = true;
    }

    fn node_removed(&mut self, _: &NodeRef<'_>) {}
}

/// VoiceOver says the message once each time it appears, and can read each of its texts.
pub fn assert_message_is_said_once(
    window: &mut Runtime<Ui>,
    texts: &[&str],
    show: impl Fn(&mut Ui, bool),
) {
    let once = [(Role::Status, Urgency::Polite, texts.join(" "))];
    let mut voiceover = VoiceOver::listen(window);
    for _ in 0..2 {
        window.update(|ui, _| show(ui, true));
        settle(window);
        assert_eq!(voiceover.news(window), once);
        let readable = voiceover.static_texts();
        assert!(
            texts
                .iter()
                .all(|it| readable.iter().any(|text| text == it))
        );
        window.update(Ui::refresh);
        settle(window);
        assert_eq!(voiceover.news(window), [], "{texts:?} is said once");
        window.update(|ui, _| show(ui, false));
        settle(window);
        assert_eq!(voiceover.news(window), [], "{texts:?} is gone");
    }
}

/// No text is shortened, or drawn outside its own box or the width of the window.
pub fn assert_nothing_is_cut(window: &Runtime<Ui>, width: f32) {
    for it in window.elements() {
        let (Some(text), Some([needs, tall])) = (&it.text, it.text_size) else {
            continue;
        };
        let [x, _, w, h] = it.rect;
        assert!(!it.text_cut, "shortened: {text}");
        assert!(needs <= w + 0.6 && tall <= h + 0.6, "cut: {text}");
        assert!(x >= 0.0 && x + w <= width + 0.6, "outside: {text}");
    }
}

/// Writes what the window looks like, when `TURNLILT_PICTURES` names a folder.
pub fn picture(name: &str, view: View, size: (f32, f32), make: fn() -> Ui) {
    let Some(folder) = std::env::var_os("TURNLILT_PICTURES") else {
        return;
    };
    for look in LOOKS {
        let app = App::new(AppSpec::new(name.to_owned(), size, make, view));
        let mut stepper = app
            .headless_stepper(HeadlessStepperConfig {
                size: Some(size),
                scale: 2.0,
                dark: look.dark,
                ..HeadlessStepperConfig::default()
            })
            .unwrap();
        let wall = Duration::from_millis(START.unsigned_abs() + 12 * 60_000);
        let runtime = stepper.runtime_mut();
        runtime.set_wall_time(UNIX_EPOCH + wall);
        runtime.set_system_increased_contrast(look.contrast);
        runtime.update(|_, tx| load_serif(tx));
        let mut frame = stepper.step_and_read_rgba().unwrap();
        for _ in 0..40 {
            frame = stepper.step_and_read_rgba().unwrap();
        }
        let theme = match (look.dark, look.contrast) {
            (false, false) => "light",
            (true, false) => "dark",
            (false, true) => "light_contrast",
            (true, true) => "dark_contrast",
        };
        let file = format!("{name}-{theme}-{}x{}.rgba", frame.0.width, frame.0.height);
        std::fs::write(Path::new(&folder).join(file), &frame.0.bytes).unwrap();
    }
}
