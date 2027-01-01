use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use rune::rune_a11y::{
    A11yTree, BridgeChangeHandler, ChangeFlags, FilterResult, Live as Urgency, NodeRef, Role,
    common_filter,
};
use rune::{App, AppSpec, Env, Runtime};
use turnlilt_core::Core;

use super::*;
use crate::app::{Command, Request};
use crate::capture::OpenCore;
use crate::panel_content::StyleChange;
use crate::testing::{
    LIGHT, LOOKS, assert_nothing_is_cut, element, focused, picture, saved_ui, state, ui, window,
    words,
};

const TALL: (f32, f32) = (SIZE.0, 520.0);

struct Live {
    // Forced by Rust: fields drop in this order, and the window waits for the saver.
    go_on: Option<Sender<()>>,
    window: Runtime<Ui>,
    core: Arc<Core>,
    _profile: tempfile::TempDir,
}

impl Live {
    fn open() -> Self {
        let profile = tempfile::tempdir().unwrap();
        let app = App::new(AppSpec::new("Turnlilt", TALL, || ui("none".as_ref()), view));
        let handle = app.handle();
        let mut window = app.headless_runtime(TALL, Env::default());
        let core = Core::open(profile.path()).map(OpenCore::from);
        window.update(|ui, tx| {
            ui.app = Some(handle);
            ui.opened(core, tx);
        });
        let core = window.state.core.as_ref().unwrap().share();
        let mut live = Self {
            window,
            core,
            go_on: None,
            _profile: profile,
        };
        live.draw();
        live
    }

    fn draw(&mut self) {
        crate::testing::settle(&mut self.window);
    }

    fn pick(&mut self, control: &str, item: Option<&str>) {
        let (go_on, wait) = channel::<()>();
        let saver = self.window.state.saver.as_ref().unwrap();
        saver.save(move |_| wait.recv(), |_| {});
        self.go_on = Some(go_on);
        self.window.click_by_role("combobox", control);
        self.window.resolve_popup(item).unwrap();
        self.draw();
    }

    fn saving(&self) -> bool {
        let ui = &self.window.state;
        ui.saving_shortcut || ui.settings.saving_keep_audio || ui.settings.saving_captions.is_some()
    }

    fn answer(&mut self) {
        assert!(self.saving());
        self.go_on = None;
        let late = Instant::now() + Duration::from_secs(20);
        while self.saving() {
            assert!(Instant::now() < late, "no answer");
            std::thread::sleep(Duration::from_millis(1));
            self.draw();
        }
        self.draw();
    }

    fn fail(&mut self, request: Request) {
        self.saved(request, true);
    }

    fn saved(&mut self, request: Request, failed: bool) {
        self.window.update(|ui, tx| ui.saved(request, failed, tx));
        self.draw();
    }

    fn control(&self, name: &str) -> (String, bool) {
        let it = self.window.find_by_role("combobox", name).unwrap();
        let texts = self.window.elements();
        let inside =
            |text: &rune::ElementInfo| text.path.starts_with(&it.path) && text.text.is_some();
        let value = texts.into_iter().find(inside).unwrap();
        (value.text.unwrap(), !it.disabled)
    }

    fn shortcut(&self) -> Option<Shortcut> {
        self.core.preferences().unwrap().hide_shortcut
    }

    fn says(&self, sentence: &str) -> bool {
        words(&self.window).iter().any(|it| it == sentence)
    }
}

struct VoiceOver {
    tree: A11yTree,
}

impl VoiceOver {
    fn listen(live: &Live) -> Self {
        let tree = A11yTree::new(live.window.accessibility_tree(), true);
        Self { tree }
    }

    fn news(&mut self, live: &Live) -> Vec<LiveNode> {
        let mut heard = AnnouncedByRune::default();
        let update = live.window.accessibility_tree();
        self.tree.apply_update(update, &mut heard);
        heard.0
    }

    fn live_nodes(&self) -> Vec<LiveNode> {
        fn within(node: NodeRef<'_>) -> Vec<LiveNode> {
            let inside = node.children().flat_map(within);
            live_node(&node).into_iter().chain(inside).collect()
        }
        within(self.tree.root())
    }
}

type LiveNode = (Role, Urgency, String);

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
struct AnnouncedByRune(Vec<LiveNode>);

impl BridgeChangeHandler for AnnouncedByRune {
    fn node_added(&mut self, node: &NodeRef<'_>) {
        self.0.extend(live_node(node));
    }

    fn node_updated(&mut self, old: &NodeRef<'_>, new: &NodeRef<'_>, _: ChangeFlags) {
        let now = live_node(new);
        if now != live_node(old) {
            self.0.extend(now);
        }
    }

    fn focus_moved(&mut self, _: Option<&NodeRef<'_>>, _: Option<&NodeRef<'_>>) {}

    fn node_removed(&mut self, _: &NodeRef<'_>) {}
}

const FAILED: &str = "Couldn’t save the shortcut. Try again.";
const NOT_KEPT: &str = "Couldn’t save this setting. Try again.";

#[test]
fn a_new_profile_shows_the_default_shortcut() {
    let live = Live::open();
    let all = "⌃⇧⌘  Control-Shift-Command".to_owned();
    assert_eq!(live.control("Shortcut modifiers"), (all, true));
    assert_eq!(live.control("Shortcut key"), ("H".to_owned(), true));
    assert!(live.says("Works in every app. It only hides, and never shows them again."));
}

#[test]
fn only_the_saved_shortcut_is_shown_and_only_its_controls_wait() {
    let mut live = Live::open();
    live.pick("Shortcut key", Some("J"));
    assert_eq!(live.control("Shortcut key"), ("H".to_owned(), false));
    assert!(!live.control("Shortcut modifiers").1);
    assert!(live.control("Keep audio").1);
    live.answer();
    assert_eq!(live.control("Shortcut key"), ("J".to_owned(), true));
    assert_eq!(live.shortcut().unwrap().key, 'J');
}

#[test]
fn a_failed_save_keeps_the_saved_value_and_choosing_again_retries() {
    let mut live = Live::open();
    let refused = Shortcut {
        key: 'J',
        control: false,
        command: false,
        ..Shortcut::DEFAULT
    };
    live.window
        .update(|ui, _| ui.set_hide_shortcut(Some(refused)));
    live.answer();
    assert_eq!(live.control("Shortcut key"), ("H".to_owned(), true));
    assert!(live.says(FAILED));
    live.pick("Shortcut key", Some("K"));
    assert!(live.says(FAILED), "it stays until a save works");
    live.answer();
    assert!(!live.says(FAILED));
    assert_eq!(live.control("Shortcut key"), ("K".to_owned(), true));
}

#[test]
fn voiceover_says_a_failed_save_once_and_again_after_a_save_that_worked() {
    for (request, message) in [
        (Request::Shortcut, FAILED),
        (Request::KeepAudio, NOT_KEPT),
        (Request::Captions, messages::CAPTIONS_NOT_SAVED),
    ] {
        let mut live = Live::open();
        let mut voiceover = VoiceOver::listen(&live);
        assert_eq!(voiceover.live_nodes(), [], "{request:?}");
        let text = (Role::Label, Urgency::Polite, message.to_owned());
        for _ in 0..2 {
            live.fail(request);
            assert_eq!(voiceover.news(&live), std::slice::from_ref(&text));
            assert_eq!(voiceover.live_nodes(), std::slice::from_ref(&text));
            live.window.update(Ui::refresh);
            live.draw();
            assert_eq!(voiceover.news(&live), [], "{request:?} is said once");
            live.saved(request, false);
            assert_eq!(voiceover.news(&live), [], "{request:?} worked");
            assert_eq!(voiceover.live_nodes(), [], "{request:?} worked");
        }
    }
}

#[test]
fn off_keeps_the_key_for_when_it_is_turned_on_again() {
    let mut live = Live::open();
    live.pick("Shortcut key", Some("J"));
    live.answer();
    live.pick("Shortcut modifiers", Some(OFF));
    live.answer();
    assert_eq!(live.shortcut(), None);
    assert_eq!(live.control("Shortcut modifiers"), (OFF.to_owned(), true));
    assert_eq!(live.control("Shortcut key"), ("J".to_owned(), false));
    live.pick("Shortcut modifiers", Some("0"));
    live.answer();
    let expected = Shortcut {
        key: 'J',
        ..MODIFIERS[0]
    };
    assert_eq!(live.shortcut(), Some(expected));
}

#[test]
fn a_dismissed_menu_changes_nothing() {
    let mut live = Live::open();
    for control in ["Shortcut modifiers", "Shortcut key", "Keep audio"] {
        live.pick(control, None);
        assert!(live.control(control).1, "{control} saves nothing");
    }
    assert!(!live.saving());
}

#[test]
fn every_menu_checks_the_saved_value_and_every_choice_is_valid() {
    let mut live = Live::open();
    for (control, checked, count) in [
        ("Shortcut modifiers", "8", 13),
        ("Shortcut key", "H", 36),
        ("Keep audio", OFF, 5),
        ("Text size", "Medium", 4),
        ("Panel opacity", "100%", 3),
        ("Show Vietnamese", ON, 2),
    ] {
        live.window.click_by_role("combobox", control);
        let menu = live.window.popup_menu().unwrap();
        assert_eq!(menu.selected.as_deref(), Some(checked), "{control}");
        assert_eq!(menu.entries.len(), count, "{control}");
        live.window.resolve_popup(None).unwrap();
    }
    assert!(MODIFIERS.iter().all(Shortcut::is_valid));
    let mut shown: Vec<_> = MODIFIERS.iter().map(modifiers).collect();
    shown.sort();
    shown.dedup();
    assert_eq!(shown.len(), MODIFIERS.len());
}

#[test]
fn keep_audio_saves_every_value_and_says_how_long_audio_stays() {
    let mut live = Live::open();
    for (value, title) in KEEP_AUDIO.into_iter().rev() {
        live.pick("Keep audio", Some(title));
        assert!(!live.control("Keep audio").1);
        assert!(
            live.control("Shortcut key").1,
            "the shortcut can still change"
        );
        live.answer();
        assert_eq!(live.control("Keep audio"), (title.to_owned(), true));
        assert_eq!(live.core.preferences().unwrap().keep_audio, value);
        assert!(live.says(audio_help(value)));
        let days = title.strip_suffix(" Days");
        assert!(days.is_none_or(|days| audio_help(value).contains(days)));
    }
    live.fail(Request::KeepAudio);
    assert!(live.says(NOT_KEPT) && !live.says(FAILED));
    assert_eq!(live.control("Keep audio"), (OFF.to_owned(), true));
    live.pick("Keep audio", Some("7 Days"));
    live.answer();
    assert!(!live.says(NOT_KEPT));
}

#[test]
fn each_caption_setting_is_saved_without_changing_the_others() {
    let mut live = Live::open();
    let mut expected = CaptionStyle::default();
    for (control, title) in [
        ("Text size", "Extra Large"),
        ("Panel opacity", "80%"),
        ("Show Vietnamese", OFF),
        ("Text size", "Small"),
        ("Show Vietnamese", ON),
    ] {
        match title {
            "Extra Large" => expected.size = TextSize::XL,
            "Small" => expected.size = TextSize::S,
            "80%" => expected.opacity = turnlilt_core::Opacity::Percent80,
            wanted => expected.vietnamese = wanted == ON,
        }
        live.pick(control, Some(title));
        assert!(!live.control("Panel opacity").1, "one change at a time");
        assert!(live.control("Shortcut key").1);
        live.answer();
        assert_eq!(live.control(control), (title.to_owned(), true));
        assert_eq!(live.core.preferences().unwrap().captions, expected);
    }
    live.fail(Request::Captions);
    let said = words(&live.window).into_iter();
    let failed = said.filter(|it| it == messages::CAPTIONS_NOT_SAVED);
    assert_eq!(failed.count(), 1, "in its own row only");
    assert_eq!(live.control("Text size"), ("Small".to_owned(), true));
    live.pick("Text size", Some("Large"));
    live.answer();
    assert!(!live.says(messages::CAPTIONS_NOT_SAVED));
}

#[test]
fn a_failed_save_of_the_captions_shows_beside_other_problems() {
    let mut live = Live::open();
    live.fail(Request::Placement);
    live.fail(Request::Captions);
    assert!(live.says(messages::PLACEMENT_NOT_SAVED));
    assert!(live.says(messages::CAPTIONS_NOT_SAVED));
}

#[test]
fn a_second_press_while_the_first_one_is_saved_is_not_lost() {
    let mut live = Live::open();
    live.window.update(|ui, tx| {
        for _ in 0..2 {
            ui.run(Command::ChangeStyle(StyleChange::Larger), tx);
        }
    });
    live.answer();
    assert_eq!(live.core.preferences().unwrap().captions.size, TextSize::XL);
}

#[test]
fn changes_accepted_before_quit_are_saved() {
    let mut live = Live::open();
    live.pick("Shortcut key", Some("J"));
    live.go_on = None;
    live.window.update(|ui, _| {
        ui.quit();
    });
    assert_eq!(live.shortcut().unwrap().key, 'J');
}

#[test]
fn the_controls_wait_for_the_profile() {
    let profile = tempfile::tempdir().unwrap();
    let window = window(ui(profile.path()), view, TALL, LIGHT);
    let controls = window.elements().into_iter();
    let controls: Vec<_> = controls.filter(|it| it.role == "combobox").collect();
    assert_eq!(controls.len(), 6);
    assert!(controls.iter().all(|it| it.disabled));
}

type Case = (&'static str, fn() -> Ui);

const STATES: [Case; 6] = [
    ("saved", saved_ui),
    ("saving", || {
        let mut ui = saved_ui();
        ui.saving_shortcut = true;
        ui.settings.saving_keep_audio = true;
        ui.settings.saving_captions = Some(CaptionStyle::default());
        ui
    }),
    ("failed", || {
        let mut ui = saved_ui();
        ui.problems.shortcut_not_saved = true;
        ui.settings.keep_audio_not_saved = true;
        ui
    }),
    ("conflict", || {
        let mut ui = saved_ui();
        ui.problems.shortcut_taken = Some(Shortcut::DEFAULT);
        state(&mut ui).preferences.keep_audio = KeepAudio::Days90;
        ui
    }),
    ("off", || {
        let mut ui = saved_ui();
        let preferences = &mut state(&mut ui).preferences;
        preferences.hide_shortcut = None;
        preferences.keep_audio = KeepAudio::UntilDeleted;
        ui
    }),
    ("no-profile", || {
        let mut ui = ui(std::path::Path::new("none"));
        ui.problems.profile = Some(crate::messages::UNEXPECTED);
        ui
    }),
];

#[test]
fn every_state_has_its_own_sentence_and_nothing_is_cut() {
    let conflict = "⌃⇧⌘H is used by macOS or another app. Choose another shortcut in Settings.";
    let sentences = [
        None,
        None,
        Some(FAILED),
        Some(conflict),
        None,
        Some(crate::messages::UNEXPECTED),
    ];
    for ((name, make), sentence) in STATES.into_iter().zip(sentences) {
        assert_eq!(make().problem().as_deref(), sentence, "{name}");
        for look in LOOKS {
            let window = window(make(), view, TALL, look);
            assert_nothing_is_cut(&window, TALL.0);
            let shown = words(&window);
            assert!(sentence.is_none_or(|it| shown.iter().any(|word| word == it)));
        }
        picture(&format!("settings-{name}"), view, TALL, make);
    }
}

#[test]
fn the_first_control_has_the_keyboard_only_with_keyboard_navigation() {
    for (name, make) in STATES {
        assert_eq!(focused(&window(make(), view, TALL, LIGHT)), None, "{name}");
        let mut ui = make();
        ui.keyboard_navigation = || true;
        let window = window(ui, view, TALL, LIGHT);
        let waits = element(&window, "modifiers").unwrap().disabled;
        let expected = (!waits).then_some("modifiers");
        assert_eq!(focused(&window).as_deref(), expected, "{name}");
    }
}

#[test]
fn a_change_during_a_save_is_not_accepted() {
    let mut live = Live::open();
    let (go_on, wait) = channel::<()>();
    let saver = live.window.state.saver.as_ref().unwrap();
    saver.save(move |_| wait.recv(), |_| {});
    live.go_on = Some(go_on);
    let shortcut = |key| Shortcut {
        key,
        ..Shortcut::DEFAULT
    };
    live.window.update(|ui, _| {
        ui.set_hide_shortcut(Some(shortcut('J')));
        ui.set_hide_shortcut(Some(shortcut('K')));
        ui.set_keep_audio(KeepAudio::Days7);
        ui.set_keep_audio(KeepAudio::Days30);
    });
    live.answer();
    let saved = live.core.preferences().unwrap();
    assert_eq!(saved.hide_shortcut.unwrap().key, 'J');
    assert_eq!(saved.keep_audio, KeepAudio::Days7);
}
