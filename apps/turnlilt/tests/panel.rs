//! The live panel without a screen. AppKit needs the main thread, so this runs without the test
//! harness. No window is shown. The outside journeys prove focus and clicks.
#![allow(unsafe_code)] // asks for accessibility values as assistive technology does

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{NSApplication, NSView};
use objc2_foundation::{NSArray, NSString};
use turnlilt_app::app::Command;
use turnlilt_app::controls::Icon;
use turnlilt_app::meeting_text::Controls;
use turnlilt_app::platform::LivePanel;
use turnlilt_app::reply::Content;
use turnlilt_app::sample;
use turnlilt_core::Core;

/// Prints what the test harness prints, because CI and `verify.sh` count the tests in it.
fn main() {
    println!("running 1 test");
    let passed = std::panic::catch_unwind(the_panel_says_and_does_what_the_state_allows).is_ok();
    let (word, passed, failed) = if passed {
        ("ok", 1, 0)
    } else {
        ("FAILED", 0, 1)
    };
    println!("test the_panel_says_and_does_what_the_state_allows ... {word}\n");
    println!(
        "test result: {word}. {passed} passed; {failed} failed; 0 ignored; 0 measured; 0 filtered out;"
    );
    std::process::exit(if failed == 0 { 0 } else { 101 });
}

fn the_panel_says_and_does_what_the_state_allows() {
    let main = MainThreadMarker::new().expect("tests without the harness run on the main thread");
    let _app = NSApplication::sharedApplication(main);
    let profile = tempfile::tempdir().unwrap();
    let core = Arc::new(Core::open(profile.path()).unwrap());
    let commands = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&commands);
    let panel = LivePanel::new(
        main,
        core,
        Rc::new(move |command| seen.borrow_mut().push(command)),
    );
    let window = panel.window();

    assert!(!window.canBecomeKeyWindow() && !window.canBecomeMainWindow());
    assert!(
        !window.canHide(),
        "closing Settings hides the app, but never the panel"
    );
    assert_eq!(window.title().to_string(), "Suggestions");

    let view = window.contentView().unwrap();
    // The heights of the design at reading size M.
    let mut heights = Vec::new();
    for reply in sample::replies() {
        let spoken = reply.sentences.iter().map(|phrases| phrases.join(" "));
        let expected: Vec<String> = std::iter::once(reply.context.clone())
            .chain(spoken)
            .collect();
        panel.show(reply.into());
        heights.push(panel.height());
        let children = children(&view);
        assert_eq!(names(&children, "AXStaticText"), expected);
        assert_eq!(
            names(&children, "AXButton"),
            ["Hide Suggestions", "Stop Meeting"]
        );
    }
    assert_eq!(heights, [50.0, 87.0, 215.0, 296.0]);

    let children = children(&view);
    let button = |name: &str| {
        let button = children
            .iter()
            .find(|child| text(child, "label") == name)
            .unwrap();
        Retained::clone(button).downcast::<NSView>().unwrap()
    };
    let (hide, stop) = (button("Hide Suggestions"), button("Stop Meeting"));
    assert_eq!(
        hide.alphaValue(),
        0.0,
        "invisible until needed, but always in the tree"
    );
    // SAFETY: a button takes a press.
    assert!(unsafe { msg_send![&*stop, accessibilityPerformPress] });
    assert_eq!(*commands.borrow(), [Command::Stop]);

    assert!(window.makeFirstResponder(Some(&hide)));
    assert_eq!(
        (hide.alphaValue(), stop.alphaValue()),
        (1.0, 1.0),
        "focus shows both"
    );
    assert!(window.makeFirstResponder(None));
    assert_eq!(hide.alphaValue(), 0.0);

    // How the meeting ended: a message, and Dismiss that is always there.
    let saved = Content {
        context: "Saved".to_owned(),
        icon: Some(Icon::Done),
        sentences: Vec::new(),
        controls: Controls::Outcome,
        microphone: false,
    };
    panel.show(saved);
    let children = self::children(&view);
    assert_eq!(names(&children, "AXStaticText"), ["Saved"]);
    assert_eq!(names(&children, "AXButton"), ["Dismiss"]);
    let dismiss = children
        .iter()
        .find(|child| text(child, "label") == "Dismiss");
    let dismiss = Retained::clone(dismiss.unwrap())
        .downcast::<NSView>()
        .unwrap();
    assert_eq!(dismiss.alphaValue(), 1.0);
    // SAFETY: a button takes a press.
    assert!(unsafe { msg_send![&*dismiss, accessibilityPerformPress] });
    assert!(matches!(
        commands.borrow().last(),
        Some(Command::Dismiss(_))
    ));
    // While it saves there is nothing left to stop.
    let saving = Content {
        context: "Saving…".to_owned(),
        icon: Some(Icon::Busy),
        sentences: Vec::new(),
        controls: Controls::Saving,
        microphone: false,
    };
    panel.show(saving);
    let children = self::children(&view);
    assert_eq!(names(&children, "AXButton"), ["Hide Suggestions"]);
    assert!(!window.isVisible(), "a reply never reveals the panel");
}

fn children(view: &NSView) -> Vec<Retained<AnyObject>> {
    // SAFETY: a view answers with an array or nil.
    let children: Option<Retained<NSArray<AnyObject>>> =
        unsafe { msg_send![view, accessibilityChildren] };
    children
        .map(|children| children.to_vec())
        .unwrap_or_default()
}

fn names(elements: &[Retained<AnyObject>], role: &str) -> Vec<String> {
    let part = if role == "AXButton" { "label" } else { "value" };
    let matching = elements
        .iter()
        .filter(|element| text(element, "role") == role);
    matching.map(|element| text(element, part)).collect()
}

fn text(element: &AnyObject, part: &str) -> String {
    // SAFETY: every element answers these with an object or nil.
    let text: Option<Retained<AnyObject>> = unsafe {
        match part {
            "role" => msg_send![element, accessibilityRole],
            "label" => msg_send![element, accessibilityLabel],
            _ => msg_send![element, accessibilityValue],
        }
    };
    let text = text.and_then(|text| text.downcast::<NSString>().ok());
    text.map(|text| text.to_string()).unwrap_or_default()
}
