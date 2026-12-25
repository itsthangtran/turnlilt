//! Draws windows without a screen. It proves layout and words, never focus.

use std::path::Path;
use std::sync::Arc;

use rune::tooling::HeadlessStepperConfig;
use rune::{App, AppSpec, Cx, El, ElementInfo, Env, Runtime};
use turnlilt_core::{Core, State};

use crate::app::Ui;
use crate::launch::LaunchOptions;

pub type View = fn(&Ui, &mut Cx<Ui>) -> El;

pub fn ui(profile: &Path) -> Ui {
    Ui::new(LaunchOptions {
        profile: profile.to_owned(),
        sample_meeting: false,
    })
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

/// Draws until nothing moves. A long list adds its rows over a few frames.
pub fn settle(window: &mut Runtime<Ui>) {
    for _ in 0..4 {
        window.frame(0.0);
        window.settle_all();
    }
    window.frame(0.0);
}

pub fn window(ui: Ui, view: View, size: (f32, f32), dark: bool) -> Runtime<Ui> {
    let mut window = Runtime::new(ui, view, size, Env::new(dark, 2.0));
    settle(&mut window);
    window
}

/// The element with this key, or nothing when it is not drawn.
pub fn element(window: &Runtime<Ui>, key: &str) -> Option<ElementInfo> {
    let mut elements = window.elements().into_iter();
    elements.find(|it| it.key.as_deref() == Some(key))
}

/// Every text that the window draws.
pub fn words(window: &Runtime<Ui>) -> Vec<String> {
    let elements = window.elements();
    elements.into_iter().filter_map(|it| it.text).collect()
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
    for dark in [false, true] {
        let app = App::new(AppSpec::new(name.to_owned(), size, make, view));
        let mut stepper = app
            .headless_stepper(HeadlessStepperConfig {
                size: Some(size),
                scale: 2.0,
                dark,
                ..HeadlessStepperConfig::default()
            })
            .unwrap();
        let mut frame = stepper.step_and_read_rgba().unwrap();
        for _ in 0..40 {
            frame = stepper.step_and_read_rgba().unwrap();
        }
        let theme = if dark { "dark" } else { "light" };
        let file = format!("{name}-{theme}-{}x{}.rgba", frame.0.width, frame.0.height);
        std::fs::write(Path::new(&folder).join(file), &frame.0.bytes).unwrap();
    }
}
