//! Measures a Rune overlay as the live panel. Prints one line per finding and ends by itself.
//!
//!   panel_probe [--window [--release-gpu] | [--faint] [--described]] [--stress-seconds 20] [--idle-seconds 10]
//!
//! It opens a panel, so it needs an unlocked screen and a quiet Mac. It registers no shortcut,
//! reads only its own process and never stays: a hard deadline ends it. `--described` gives every
//! element its own role description, which may avoid the deadlock of Rune issue 11862. `--faint`
//! draws Hide and Stop at an opacity of 0.02 instead of 0, because Rune leaves everything up to 0.01
//! out of the accessibility tree. `--window` checks an ordinary window with two buttons instead, and
//! what the app keeps in memory after its windows close. With `--release-gpu`, Rune gives its GPU
//! device back then. This mode activates the probe, as opening Settings would.
//! `--keyboard` compares Tab, Shift-Tab, Space and Return in a Rune window with a plain AppKit
//! window that has the same buttons. `--keyboard-change` does so again after macOS's Keyboard
//! navigation setting changed while the probe runs. It changes that setting, so only for a hosted Mac.
//!
//! Exit codes: 0 measured, 1 a requirement failed, 3 the main thread hung.
#![allow(unsafe_code)] // sends AppKit messages to accessibility objects without a Rust type

use std::process;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, mpsc};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSButton, NSColor, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSOperationQueue, NSPoint, NSRect, NSSize, NSString};
use rune::{
    App, AppHandle, AppSpec, Cx, El, OverlayHandle, OverlayOptions, OverlaySpec, SharedWindowSpec,
    col, el, row, text,
};
use turnlilt_app::theme::{self, Palette};

const WINDOW: &str = "Turnlilt window probe";
const LARGE: &str = "Turnlilt large window probe";
const HANG: Duration = Duration::from_secs(5);
/// A longer wait on Hide, Show or Stop is a failed requirement.
const STALL: Duration = Duration::from_millis(100);
const DEADLINE: Duration = Duration::from_secs(180);

static DESCRIBED: AtomicBool = AtomicBool::new(false);
static FAINT: AtomicBool = AtomicBool::new(false);
static FAILED: AtomicBool = AtomicBool::new(false);
static FOCUSED: AtomicBool = AtomicBool::new(false);
static STOPS: AtomicU64 = AtomicU64::new(0);
static CANCELS: AtomicU64 = AtomicU64::new(0);
static SAVES: AtomicU64 = AtomicU64::new(0);
static HIDES: AtomicU64 = AtomicU64::new(0);
static FRAMES: AtomicU64 = AtomicU64::new(0);
static STAGE: Mutex<&str> = Mutex::new("launch");

struct Reply {
    number: u64,
    focused: [bool; 2],
}

fn named(element: El, role: &'static str) -> El {
    if DESCRIBED.load(Relaxed) {
        element.role_description(role)
    } else {
        element
    }
}

fn button(index: usize, title: &str, label: &str, count: &'static AtomicU64) -> El {
    let button = el()
        .key(label.to_owned())
        .px(12.0)
        .h(24.0)
        .role("button")
        .label(label)
        .focusable(true)
        .on_focus_change(move |reply: &mut Reply, focused, _| {
            reply.focused[index] = focused;
            FOCUSED.fetch_or(focused, Relaxed);
        })
        .on_press(move |_: &mut Reply| {
            count.fetch_add(1, Relaxed);
        })
        .child(text(title.to_owned()).font(theme::BODY).a11y_hidden());
    named(button, "button")
}

fn view(reply: &Reply, cx: &mut Cx<Reply>) -> El {
    let palette = Palette::current(cx.system_dark(), false);
    let shown = reply.focused.contains(&true);
    let words = [
        "I would start with the slow part and measure it again",
        "Mình sẽ đo lại phần chậm trước, rồi mới quyết định",
        "Then we can agree on one change",
    ];
    let count = 1 + (reply.number % 3) as usize;
    let sentences = words.iter().take(count).enumerate().map(|(index, words)| {
        let style = if index == 0 {
            theme::OPENER
        } else {
            theme::FOLLOW
        };
        let sentence = text(format!("{words}, reply {}.", reply.number))
            .font(style)
            .color(palette.text_primary)
            .wrap()
            .w_full()
            .key(format!("sentence-{index}"));
        named(sentence, "text")
    });
    let top = row()
        .w_full()
        .h(24.0)
        .gap(6.0)
        .items_center()
        .child(named(
            text("Sample question")
                .font(theme::CONTEXT)
                .color(palette.text_tertiary)
                .grow(1.0),
            "text",
        ))
        .child(
            row()
                .gap(6.0)
                .opacity(match (shown, FAINT.load(Relaxed)) {
                    (true, _) => 1.0,
                    (false, true) => 0.02,
                    (false, false) => 0.0,
                })
                .child(button(0, "Hide", "Hide Suggestions", &HIDES))
                .child(button(1, "Stop", "Stop Meeting", &STOPS)),
        );
    let panel = col()
        .w_full()
        .pt(14.0)
        .pl(36.0)
        .pb(12.0)
        .pr(20.0)
        .gap(12.0)
        .fill(palette.bg_panel)
        .radius(theme::RADIUS)
        .role("group")
        .label("Suggestion")
        .window_drag()
        .hit()
        .child(top)
        .children(sentences);
    named(panel, "group")
}

/// Runs on the main thread, from its run loop, as a request from assistive technology does.
fn on_main<R: Send + 'static>(work: impl FnOnce(MainThreadMarker) -> R + Send + 'static) -> R {
    let (sender, receiver) = mpsc::channel();
    let work = Mutex::new(Some(work));
    let block = RcBlock::new(move || {
        let main = MainThreadMarker::new().expect("the main queue runs on the main thread");
        if let Some(work) = work.lock().unwrap().take() {
            let _ = sender.send(work(main));
        }
    });
    // SAFETY: the block owns what it captures, and all of that may move to the main thread.
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&block) };
    receiver.recv_timeout(HANG).unwrap_or_else(|_| hung())
}

fn hung() -> ! {
    println!(
        "HANG in {}: the main thread did not answer for {HANG:?}",
        STAGE.lock().unwrap()
    );
    // Where the main thread waits. The file name comes from the caller, so no path is chosen here.
    if let Some(file) = std::env::var_os("PROBE_SAMPLE") {
        let _ = process::Command::new("/usr/bin/sample")
            .args([process::id().to_string(), "1".into(), "-file".into()])
            .arg(file)
            .stdout(process::Stdio::null())
            .status();
    }
    process::exit(3)
}

fn stage(name: &'static str) {
    *STAGE.lock().unwrap() = name;
}

fn check(name: &str, passed: bool, detail: impl std::fmt::Display) {
    println!("{} {name}: {detail}", if passed { "ok  " } else { "FAIL" });
    if !passed {
        FAILED.store(true, Relaxed);
    }
}

fn panel(main: MainThreadMarker, number: isize) -> Retained<NSWindow> {
    NSApplication::sharedApplication(main)
        .windowWithWindowNumber(number)
        .expect("the panel exists")
}

/// Whether the element knows the question. AppKit's own elements do not know all of them.
fn answers(object: &AnyObject, question: Sel) -> bool {
    // SAFETY: every object of AppKit answers this one.
    unsafe { msg_send![object, respondsToSelector: question] }
}

fn string(object: &AnyObject, name: &str) -> String {
    let question = match name {
        "role" => sel!(accessibilityRole),
        "roleDescription" => sel!(accessibilityRoleDescription),
        "label" => sel!(accessibilityLabel),
        "title" => sel!(accessibilityTitle),
        _ => sel!(accessibilityValue),
    };
    if !answers(object, question) {
        return String::new();
    }
    // SAFETY: the element knows the question, and answers with an object or nil.
    let value: Option<Retained<AnyObject>> =
        unsafe { msg_send![object, performSelector: question] };
    value
        .and_then(|value| value.downcast::<NSString>().ok())
        .map(|value| value.to_string())
        .unwrap_or_default()
}

/// Every element below, with its parents first.
fn walk(object: &AnyObject, visit: &mut dyn FnMut(&AnyObject)) {
    if !answers(object, sel!(accessibilityChildren)) {
        return;
    }
    // SAFETY: the element knows the question, and answers with an array or nil.
    let children: Option<Retained<NSArray<AnyObject>>> =
        unsafe { msg_send![object, accessibilityChildren] };
    for child in children.iter().flat_map(|children| children.iter()) {
        visit(&child);
        walk(&child, visit);
    }
}

fn find(window: &NSWindow, label: &str) -> Option<Retained<AnyObject>> {
    let mut found = None;
    walk(window, &mut |object| {
        if string(object, "role") == "AXButton"
            && [string(object, "label"), string(object, "title")]
                .iter()
                .any(|name| name == label)
        {
            // SAFETY: a live object, kept by this reference.
            found = unsafe { Retained::retain(std::ptr::from_ref(object).cast_mut()) };
        }
    });
    found
}

fn press(number: isize, label: &'static str) -> bool {
    on_main(move |main| {
        find(&panel(main, number), label).is_some_and(|button| {
            // SAFETY: a button takes a press.
            unsafe { msg_send![&*button, accessibilityPerformPress] }
        })
    })
}

fn wait_until(limit: Duration, mut done: impl FnMut() -> bool) -> Option<Duration> {
    let start = Instant::now();
    while start.elapsed() < limit {
        if done() {
            return Some(start.elapsed());
        }
        sleep(Duration::from_micros(500));
    }
    None
}

/// The longest time the main thread was busy while `work` ran.
fn longest_stall(work: impl FnOnce()) -> Duration {
    let running = AtomicBool::new(true);
    thread::scope(|scope| {
        let beat = scope.spawn(|| {
            let mut longest = Duration::ZERO;
            while running.load(Relaxed) {
                let start = Instant::now();
                on_main(|_| ());
                longest = longest.max(start.elapsed());
                sleep(Duration::from_millis(2));
            }
            longest
        });
        work();
        running.store(false, Relaxed);
        beat.join().unwrap()
    })
}

fn cpu() -> Duration {
    // SAFETY: getrusage fills the structure it is given.
    let usage = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut usage);
        usage
    };
    let time = |time: libc::timeval| Duration::new(time.tv_sec as u64, time.tv_usec as u32 * 1000);
    time(usage.ru_utime) + time(usage.ru_stime)
}

fn footprint() -> f64 {
    // SAFETY: the call fills the version of the structure that it is told.
    unsafe {
        let mut info: libc::rusage_info_v4 = std::mem::zeroed();
        libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V4, (&raw mut info).cast());
        info.ri_phys_footprint as f64 / 1_048_576.0
    }
}

fn idle(name: &str, time: Duration) {
    sleep(Duration::from_secs(2));
    let (start, frames) = (cpu(), FRAMES.load(Relaxed));
    sleep(time);
    let used = 100.0 * (cpu() - start).as_secs_f64() / time.as_secs_f64();
    let frames = FRAMES.load(Relaxed) - frames;
    check(
        &format!("idle {name}"),
        used < 1.0,
        format!("{used:.2}% CPU, {frames} frames, {:.0} MB", footprint()),
    );
}

fn worst(times: &mut [Duration]) -> String {
    times.sort();
    format!(
        "median {:.1?}, longest {:.1?} of {}",
        times[times.len() / 2],
        times[times.len() - 1],
        times.len()
    )
}

/// What assistive technology and the outside journeys need of a button. False without one.
fn controls(number: isize, name: &'static str, count: &'static AtomicU64) -> bool {
    stage("tree");
    let found = wait_until(HANG, || {
        on_main(move |main| find(&panel(main, number), name).is_some())
    });
    let tree = on_main(move |main| {
        let mut lines = Vec::new();
        walk(&panel(main, number), &mut |object| {
            let parts = ["role", "roleDescription", "label", "title", "value"];
            lines.push(parts.map(|part| string(object, part)).join(" | "));
        });
        lines
    });
    for line in &tree {
        println!("info element: {line}");
    }
    check(
        "button in the tree",
        found.is_some(),
        format!("{} elements", tree.len()),
    );
    if found.is_none() {
        return false;
    }

    stage("hit test");
    let (hit, right) = on_main(move |main| {
        let window = panel(main, number);
        let Some(button) = find(&window, name) else {
            return ("the button is gone".into(), false);
        };
        // SAFETY: the frame of an element, then the element at its center.
        let (center, hit) = unsafe {
            let frame: NSRect = msg_send![&*button, accessibilityFrame];
            let center = NSPoint::new(
                frame.origin.x + frame.size.width / 2.0,
                frame.origin.y + frame.size.height / 2.0,
            );
            let hit: Option<Retained<AnyObject>> =
                msg_send![&*window, accessibilityHitTest: center];
            (center, hit)
        };
        let bounds = window.frame();
        let (x, y) = (center.x - bounds.origin.x, center.y - bounds.origin.y);
        let inside =
            (0.0..bounds.size.width).contains(&x) && (0.0..bounds.size.height).contains(&y);
        let hit = hit.map(|hit| string(&hit, "label") + &string(&hit, "title"));
        let right = inside && hit.as_deref() == Some(name);
        (
            format!("found {hit:?}, frame inside the window: {inside}"),
            right,
        )
    });
    check("hit test at the button", right, hit);

    stage("press and focus");
    let before = count.load(Relaxed);
    let taken = press(number, name);
    let ran = wait_until(HANG, || count.load(Relaxed) > before);
    check(
        "press through accessibility",
        ran.is_some(),
        format!("accepted {taken}, ran after {ran:.1?}"),
    );
    FOCUSED.store(false, Relaxed);
    focus(number, name);
    let handled = wait_until(Duration::from_secs(1), || FOCUSED.load(Relaxed));
    println!("info the app heard of the focus after {handled:.1?}");
    reports_focus("focus through accessibility", number, name);
    true
}

fn focus(number: isize, name: &'static str) {
    on_main(move |main| {
        if let Some(button) = find(&panel(main, number), name) {
            // SAFETY: a setter of every button.
            let () = unsafe { msg_send![&*button, setAccessibilityFocused: true] };
        }
    });
}

/// Whether assistive technology learns that this button has focus: from the button, and from the
/// app, which is where VoiceOver asks first.
fn reports_focus(check_name: &str, number: isize, name: &'static str) {
    let button = wait_until(Duration::from_secs(1), || {
        on_main(move |main| {
            // SAFETY: a getter of every button.
            find(&panel(main, number), name)
                .is_some_and(|button| unsafe { msg_send![&*button, isAccessibilityFocused] })
        })
    });
    let app = on_main(|main| {
        let app = NSApplication::sharedApplication(main);
        // SAFETY: the app answers with an element or nil.
        let element: Option<Retained<AnyObject>> =
            unsafe { msg_send![&*app, accessibilityFocusedUIElement] };
        element.map(|element| string(&element, "label") + &string(&element, "title"))
    });
    check(
        check_name,
        button.is_some(),
        format!("the button says so after {button:.1?}, the app names {app:?}"),
    );
}

fn window_view(_: &(), _: &mut Cx<()>) -> El {
    let button = |label: &'static str| {
        el().key(label)
            .px(12.0)
            .h(24.0)
            .role("button")
            .label(label)
            .focusable(true)
            .on_focus_change(|_: &mut (), focused, _| {
                FOCUSED.fetch_or(focused, Relaxed);
            })
            .on_press(move |_: &mut ()| {
                let count = if label == "Save" { &SAVES } else { &CANCELS };
                count.fetch_add(1, Relaxed);
            })
            .child(text(label).a11y_hidden())
    };
    let row = row()
        .gap(12.0)
        .child(button("Cancel"))
        .child(button("Save"));
    col().w_full().h_full().padding(24.0).child(row)
}

/// What holds the memory, by the kinds that macOS knows.
fn memory(name: &str) {
    sleep(Duration::from_secs(3));
    println!("info memory {name}: {:.0} MB", footprint());
    let _ = process::Command::new("/usr/bin/footprint")
        .arg(process::id().to_string())
        .status();
}

fn ordinary_window(app: &AppHandle<()>) {
    let number = |title: &'static str| {
        on_main(move |main| {
            let windows = NSApplication::sharedApplication(main).windows();
            let mut visible = windows
                .iter()
                .filter(|window| window.isVisible() && window.title().to_string() == title);
            visible.next().map(|window| window.windowNumber())
        })
    };
    let open = |title: &'static str, size: (f32, f32)| {
        app.update(move |(), tx| {
            tx.open_shared_window(SharedWindowSpec::new(title, title, size, window_view));
        });
        wait_until(HANG, || number(title).is_some())
    };
    stage("before any window");
    memory("before any window");
    stage("open the window");
    if open(WINDOW, (320.0, 120.0)).is_none() {
        return check("window", false, "not visible");
    }
    let window = number(WINDOW).expect("seen just now");
    on_main(move |main| {
        let app = NSApplication::sharedApplication(main);
        #[allow(deprecated)] // the new call only asks, and nothing here gives way to the probe
        app.activateIgnoringOtherApps(true);
        panel(main, window).makeKeyAndOrderFront(None);
    });
    let key = wait_until(HANG, || {
        on_main(move |main| panel(main, window).isKeyWindow())
    });
    println!("info the window has the keyboard after {key:.1?}");
    controls(window, "Save", &SAVES);
    stage("focus in the window");
    focus(window, "Cancel");
    reports_focus("focus moves through accessibility", window, "Cancel");
    stage("memory");
    memory("with one small window");
    if open(LARGE, (900.0, 640.0)).is_none() {
        return check("large window", false, "not visible");
    }
    memory("with a large window too");
    for title in [LARGE, WINDOW] {
        if let Some(number) = number(title) {
            on_main(move |main| panel(main, number).performClose(None));
        }
        let closed = wait_until(HANG, || number(title).is_none());
        check("close a window", closed.is_some(), title);
        memory("after closing it");
    }
    if open(LARGE, (900.0, 640.0)).is_none() {
        return check("open again", false, "not visible");
    }
    memory("with the large window again");
}

const NATIVE: &str = "AppKit window for comparison";

/// The same two buttons as in [`window_view`], made only of AppKit. A press turns a button over.
fn native_window(main: MainThreadMarker) {
    // SAFETY: plain AppKit, on the main thread. The window is kept.
    unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(main),
            NSRect::new(NSPoint::new(300.0, 300.0), NSSize::new(320.0, 120.0)),
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
            NSBackingStoreType::Buffered,
            false,
        );
        window.setReleasedWhenClosed(false);
        window.setTitle(&NSString::from_str(NATIVE));
        let content = window.contentView().expect("a window has a view");
        for (index, title) in ["Cancel", "Save"].into_iter().enumerate() {
            let button: Retained<NSButton> = msg_send![class!(NSButton), new];
            button.setTitle(&NSString::from_str(title));
            let () = msg_send![&*button, setButtonType: 1_usize]; // push on, push off
            let () = msg_send![&*button, setBezelStyle: 1_usize];
            button.setFrame(NSRect::new(
                NSPoint::new(24.0 + 100.0 * index as f64, 60.0),
                NSSize::new(90.0, 24.0),
            ));
            content.addSubview(&button);
        }
        let () = msg_send![&*window, recalculateKeyViewLoop];
        window.orderFrontRegardless();
        let _ = Retained::into_raw(window);
    }
}

/// How often each button was pressed. For AppKit, whether it is turned over.
fn presses(number: isize, native: bool) -> [u64; 2] {
    if !native {
        return [CANCELS.load(Relaxed), SAVES.load(Relaxed)];
    }
    on_main(move |main| {
        let views = panel(main, number)
            .contentView()
            .expect("a view")
            .subviews();
        // SAFETY: the two buttons that `native_window` added.
        [0, 1].map(|index| unsafe {
            let state: isize = msg_send![&*views.objectAtIndex(index), state];
            state as u64
        })
    })
}

/// Puts a key press in the app's event queue, where those of a keyboard arrive.
fn key(number: isize, code: u16, text: &'static str, flags: usize) {
    on_main(move |main| {
        let text = NSString::from_str(text);
        // SAFETY: NSEvent's own way to make a key event. The kinds are key down and key up.
        unsafe {
            let info: Retained<AnyObject> = msg_send![class!(NSProcessInfo), processInfo];
            let now: f64 = msg_send![&*info, systemUptime];
            for kind in [10_usize, 11] {
                let event: Option<Retained<AnyObject>> = msg_send![class!(NSEvent), keyEventWithType: kind,
                    location: NSPoint::ZERO, modifierFlags: flags, timestamp: now, windowNumber: number,
                    context: None::<&AnyObject>, characters: &*text, charactersIgnoringModifiers: &*text,
                    isARepeat: false, keyCode: code];
                let app = NSApplication::sharedApplication(main);
                let () = msg_send![&*app, postEvent: event.as_deref(), atStart: false];
            }
        }
    });
    sleep(Duration::from_millis(150));
}

/// The button with the focus: AppKit's own answer for an AppKit window, else what assistive
/// technology sees.
fn focused(number: isize, native: bool) -> String {
    on_main(move |main| {
        if native {
            let window = panel(main, number);
            let views = window.contentView().expect("a view").subviews();
            // SAFETY: plain getters. The first responder is only compared.
            let first: Option<Retained<AnyObject>> = unsafe { msg_send![&*window, firstResponder] };
            let at = views.iter().position(|view| {
                first.as_ref().is_some_and(|first| {
                    std::ptr::eq(
                        Retained::as_ptr(first).cast::<()>(),
                        Retained::as_ptr(&view).cast(),
                    )
                })
            });
            return at.map_or("no button", |at| ["Cancel", "Save"][at]).into();
        }
        let app = NSApplication::sharedApplication(main);
        // SAFETY: the app answers with an element or nil.
        let element: Option<Retained<AnyObject>> =
            unsafe { msg_send![&*app, accessibilityFocusedUIElement] };
        match element {
            Some(element) if string(&element, "role") == "AXButton" => {
                let label = string(&element, "label");
                if label.is_empty() {
                    string(&element, "title")
                } else {
                    label
                }
            }
            _ => "no button".into(),
        }
    })
}

/// Everything that the keys do in one window, as text, so that two windows can be compared.
fn keys(title: &'static str, native: bool) -> Vec<String> {
    let number = on_main(move |main| {
        let app = NSApplication::sharedApplication(main);
        let windows = app.windows();
        let window = windows
            .iter()
            .find(|window| window.title().to_string() == title)
            .expect("the window is open");
        #[allow(deprecated)] // the new call only asks, and nothing here gives way to the probe
        app.activateIgnoringOtherApps(true);
        window.makeKeyAndOrderFront(None);
        window.windowNumber()
    });
    let key_window = wait_until(HANG, || {
        on_main(move |main| panel(main, number).isKeyWindow())
    });
    let mut seen = vec![
        format!("has the keyboard: {}", key_window.is_some()),
        format!("before: {}", focused(number, native)),
    ];
    const SHIFT: usize = 1 << 17;
    let (tab, back) = (("Tab", "\t", 0), ("Shift-Tab", "\u{19}", SHIFT));
    for (name, text, flags) in [tab, tab, tab, back, back] {
        let from = focused(number, native);
        key(number, 48, text, flags);
        seen.push(format!("{name} at {from}: {}", focused(number, native)));
    }
    for (name, code, text) in [("Space", 49, " "), ("Return", 36, "\r")] {
        let (at, before) = (focused(number, native), presses(number, native));
        key(number, code, text, 0);
        let after = presses(number, native);
        let pressed: Vec<_> = ["Cancel", "Save"]
            .into_iter()
            .zip(before.iter().zip(after))
            .filter(|(_, (before, after))| *before != after)
            .map(|(name, _)| name)
            .collect();
        seen.push(format!("{name} at {at}: pressed {pressed:?}"));
    }
    seen
}

fn compare(when: &str) {
    let on: bool = on_main(|main| {
        // SAFETY: a plain getter of the app.
        unsafe {
            msg_send![
                &*NSApplication::sharedApplication(main),
                isFullKeyboardAccessEnabled
            ]
        }
    });
    let setting = if on { "on" } else { "off" };
    println!("info {when}: AppKit says Keyboard navigation is {setting}");
    let (native, rune) = (keys(NATIVE, true), keys(WINDOW, false));
    for (native, rune) in native.iter().zip(&rune) {
        println!("info   AppKit {native} | Rune {rune}");
    }
    // Where the focus starts can differ, so only the same key at the same button is compared.
    let shared: Vec<_> = native
        .iter()
        .filter_map(|line| line.split_once(": "))
        .filter(|(key, _)| key.contains(" at "))
        .filter_map(|(key, did)| {
            let same =
                |line: &&String| line.split_once(": ").is_some_and(|(other, _)| other == key);
            Some((key, did, rune.iter().find(same)?.split_once(": ")?.1))
        })
        .collect();
    let differ: Vec<_> = shared.iter().filter(|(_, a, b)| a != b).collect();
    let passed = shared.len() >= 3 && differ.is_empty();
    let detail = format!("{} keys compared, different: {differ:?}", shared.len());
    check(&format!("keys {when}"), passed, detail);
}

fn keyboard(app: &AppHandle<()>, change: bool) {
    stage("keyboard");
    app.update(|(), tx| {
        tx.open_shared_window(SharedWindowSpec::new(
            WINDOW,
            WINDOW,
            (320.0, 120.0),
            window_view,
        ));
    });
    on_main(native_window);
    let opened = wait_until(HANG, || {
        on_main(|main| {
            let windows = NSApplication::sharedApplication(main).windows();
            windows
                .iter()
                .any(|window| window.isVisible() && window.title().to_string() == WINDOW)
        })
    });
    if opened.is_none() {
        return check("window", false, "not visible");
    }
    sleep(Duration::from_secs(1));
    compare("as found at launch");
    if !change {
        return;
    }
    for mode in ["2", "0"] {
        let written = process::Command::new("/usr/bin/defaults")
            .args(["write", "-g", "AppleKeyboardUIMode", "-int", mode])
            .status()
            .is_ok_and(|status| status.success());
        println!("info wrote AppleKeyboardUIMode {mode}: {written}");
        sleep(Duration::from_secs(2));
        compare(&format!("after a change to {mode} while running"));
        // What System Settings tells running apps, as far as known. `defaults` does not.
        on_main(|_| {
            let name = NSString::from_str("com.apple.KeyboardUIModeDidChange");
            // SAFETY: a notification with a name and nothing else.
            unsafe {
                let center: Retained<AnyObject> =
                    msg_send![class!(NSDistributedNotificationCenter), defaultCenter];
                let () = msg_send![&*center, postNotificationName: &*name, object: None::<&NSString>,
                    userInfo: None::<&AnyObject>, deliverImmediately: true];
            }
        });
        sleep(Duration::from_secs(2));
        compare(&format!("after a change to {mode} and its notification"));
    }
}

fn scenario(handle: &OverlayHandle<Reply>, started: Instant, stress: Duration, still: Duration) {
    stage("first show");
    handle.show();
    let Some(_) = wait_until(HANG, || {
        FRAMES.load(Relaxed) > 0 && handle.window_number().is_some()
    }) else {
        return check("first frame", false, "none");
    };
    println!(
        "info launch to first frame: {:.0?}, {:.0} MB",
        started.elapsed(),
        footprint()
    );
    let number = handle.window_number().unwrap() as isize;

    stage("properties");
    let (facts, right) = on_main(move |main| {
        let panel = panel(main, number);
        let app = NSApplication::sharedApplication(main);
        let style = panel.styleMask();
        // SAFETY: a plain getter of every window.
        let restorable: bool = unsafe { msg_send![&*panel, isRestorable] };
        let facts = format!(
            "class {}, key {}, main {}, style {:#x}, level {}, behavior {:#x}, hidesOnDeactivate {}, canHide {}, restorable {}, title {:?}, shadow {}, app active {}",
            panel.class().name().to_string_lossy(),
            panel.canBecomeKeyWindow(),
            panel.canBecomeMainWindow(),
            style.0,
            panel.level(),
            panel.collectionBehavior().0,
            panel.hidesOnDeactivate(),
            panel.canHide(),
            restorable,
            panel.title().to_string(),
            panel.hasShadow(),
            app.isActive(),
        );
        let right = !panel.canBecomeKeyWindow()
            && !panel.canBecomeMainWindow()
            && style.contains(NSWindowStyleMask::NonactivatingPanel)
            && !panel.hidesOnDeactivate()
            && !app.isActive();
        (facts, right)
    });
    check("properties", right, facts);

    if !controls(number, "Stop Meeting", &STOPS) {
        return println!("info no Stop button, so nothing that needs one was checked");
    }
    let quiet = on_main(|main| {
        let app = NSApplication::sharedApplication(main);
        !app.isActive() && app.keyWindow().is_none()
    });
    check("the app stays inactive without a key window", quiet, quiet);

    stage("hide, show and stop");
    let (mut hides, mut shows, mut stops) = (Vec::new(), Vec::new(), Vec::new());
    let visible = move || on_main(move |main| panel(main, number).isVisible());
    let mut finished = true;
    let stall = longest_stall(|| {
        for _ in 0..40 {
            handle.hide();
            let hide = wait_until(HANG, || !visible());
            handle.show();
            let show = wait_until(HANG, visible);
            let (start, before) = (Instant::now(), STOPS.load(Relaxed));
            press(number, "Stop Meeting");
            let stop = wait_until(HANG, || STOPS.load(Relaxed) > before).map(|_| start.elapsed());
            let (Some(hide), Some(show), Some(stop)) = (hide, show, stop) else {
                // The main thread still answers, or `on_main` would have ended the probe.
                println!("info gave up: hide {hide:?}, show {show:?}, stop {stop:?}");
                finished = false;
                return;
            };
            hides.push(hide);
            shows.push(show);
            stops.push(stop);
            sleep(Duration::from_millis(50));
        }
    });
    check("40 rounds of hide, show and stop", finished, finished);
    if hides.is_empty() {
        return;
    }
    for (name, times) in [
        ("hide", &mut hides),
        ("show", &mut shows),
        ("stop right after show", &mut stops),
    ] {
        let text = worst(times);
        check(name, times.last().is_some_and(|time| *time < STALL), text);
    }
    check(
        "main thread during hide, show and stop",
        stall < STALL,
        format!("longest wait {stall:.1?}"),
    );

    stage("accessibility stress");
    let end = Instant::now() + stress;
    let mut reads = 0_u64;
    let stall = longest_stall(|| {
        thread::scope(|scope| {
            scope.spawn(|| {
                while Instant::now() < end {
                    handle.update(|reply, _| reply.number += 1);
                    sleep(Duration::from_millis(4));
                }
            });
            scope.spawn(|| {
                while Instant::now() < end {
                    sleep(Duration::from_millis(150));
                    handle.hide();
                    sleep(Duration::from_millis(30));
                    handle.show();
                }
            });
            while Instant::now() < end {
                reads += on_main(move |main| {
                    let mut count = 0;
                    walk(&panel(main, number), &mut |object| {
                        for name in ["role", "roleDescription", "label", "title", "value"] {
                            string(object, name);
                        }
                        count += 1;
                    });
                    count
                });
            }
        });
    });
    check(
        "accessibility stress",
        stall < STALL,
        format!("{reads} elements read in {stress:?}, longest wait {stall:.1?}"),
    );

    stage("idle");
    handle.show();
    idle("visible", still);
    let cover = on_main(move |main| {
        let frame = panel(main, number).frame();
        let frame = NSRect::new(
            NSPoint::new(frame.origin.x - 20.0, frame.origin.y - 20.0),
            NSSize::new(frame.size.width + 40.0, frame.size.height + 40.0),
        );
        // SAFETY: a plain window that this process orders in without activation and keeps.
        unsafe {
            let cover = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(main),
                frame,
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                false,
            );
            cover.setReleasedWhenClosed(false);
            cover.setBackgroundColor(Some(&NSColor::windowBackgroundColor()));
            cover.setLevel(panel(main, number).level() + 1);
            cover.orderFrontRegardless();
            Retained::into_raw(cover) as usize
        }
    });
    // A reply that arrives while the panel is covered (Rune issue 12008).
    handle.update(|reply, _| reply.number = 1);
    idle("covered", still);
    on_main(move |_| {
        // SAFETY: the pointer that was made above, given back once and on the main thread.
        let cover = unsafe { Retained::from_raw(cover as *mut NSWindow) };
        if let Some(cover) = cover {
            cover.orderOut(None);
        }
    });
    handle.hide();
    idle("hidden", still);
}

fn main() {
    let started = Instant::now();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let seconds = |name: &str, usual: u64| {
        let value = arguments
            .iter()
            .position(|argument| argument == name)
            .and_then(|at| arguments.get(at + 1));
        Duration::from_secs(value.and_then(|value| value.parse().ok()).unwrap_or(usual))
    };
    let (stress, still) = (
        seconds("--stress-seconds", 20),
        seconds("--idle-seconds", 10),
    );
    FAINT.store(
        arguments.iter().any(|argument| argument == "--faint"),
        Relaxed,
    );
    DESCRIBED.store(
        arguments.iter().any(|argument| argument == "--described"),
        Relaxed,
    );
    thread::spawn(|| {
        sleep(DEADLINE);
        println!(
            "HANG in {}: not finished after {DEADLINE:?}",
            STAGE.lock().unwrap()
        );
        process::exit(3);
    });
    let wants = |name: &str| arguments.iter().any(|argument| argument == name);
    let spec = AppSpec::without_init(WINDOW, (1.0, 1.0), |(), _| el());
    let app = App::new(AppSpec {
        families: ("system-ui", "ui-monospace"),
        ..spec
    })
    .accessory()
    .windowless()
    .args([]);
    let app = if wants("--release-gpu") {
        app.release_gpu_when_closed()
    } else {
        app
    };
    let handle = app.handle();
    let mut app = app.init(|| ());
    let change = wants("--keyboard-change");
    if change || wants("--keyboard") {
        thread::spawn(move || {
            keyboard(&handle, change);
            process::exit(i32::from(FAILED.load(Relaxed)));
        });
        app.run();
        return;
    }
    if wants("--window") {
        thread::spawn(move || {
            ordinary_window(&handle);
            process::exit(i32::from(FAILED.load(Relaxed)));
        });
        app.run();
        return;
    }
    let spec = OverlaySpec::new("panel", (440.0, 260.0), view)
        .interactive(true)
        .options(OverlayOptions::default())
        .margin(60.0)
        .on_frame_drawn(|_| {
            FRAMES.fetch_add(1, Relaxed);
        });
    let handle = app.overlay(
        spec,
        Reply {
            number: 2,
            focused: [false; 2],
        },
    );
    thread::spawn(move || {
        scenario(&handle, started, stress, still);
        process::exit(i32::from(FAILED.load(Relaxed)));
    });
    app.run();
}
