//! Measures a Rune overlay as the live panel. Prints one line per finding and ends by itself.
//!
//!   panel_probe [--window | [--faint] [--described]] [--stress-seconds 20] [--idle-seconds 10]
//!
//! It opens a panel, so it needs an unlocked screen and a quiet Mac. It registers no shortcut,
//! reads only its own process and never stays: a hard deadline ends it. `--described` gives every
//! element its own role description, which may avoid the deadlock of Rune issue 11862. `--faint`
//! draws Hide and Stop at an opacity of 0.02 instead of 0, because Rune leaves everything up to 0.01
//! out of the accessibility tree. `--window` checks an ordinary window with one button instead.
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
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, msg_send};
use objc2_app_kit::{NSApplication, NSBackingStoreType, NSColor, NSWindow, NSWindowStyleMask};
use objc2_foundation::{NSArray, NSOperationQueue, NSPoint, NSRect, NSSize, NSString};
use rune::{App, AppSpec, Cx, El, OverlayHandle, OverlayOptions, OverlaySpec, col, el, row, text};
use turnlilt_app::theme::{self, Palette};

const WINDOW: &str = "Turnlilt window probe";
const HANG: Duration = Duration::from_secs(5);
/// A longer wait on Hide, Show or Stop is a failed requirement.
const STALL: Duration = Duration::from_millis(100);
const DEADLINE: Duration = Duration::from_secs(180);

static DESCRIBED: AtomicBool = AtomicBool::new(false);
static FAINT: AtomicBool = AtomicBool::new(false);
static FAILED: AtomicBool = AtomicBool::new(false);
static STOPS: AtomicU64 = AtomicU64::new(0);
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
        .on_focus_change(move |reply: &mut Reply, focused, _| reply.focused[index] = focused)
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

fn string(object: &AnyObject, name: &str) -> String {
    // SAFETY: every element answers these with an object or nil.
    let value: Option<Retained<AnyObject>> = unsafe {
        match name {
            "role" => msg_send![object, accessibilityRole],
            "roleDescription" => msg_send![object, accessibilityRoleDescription],
            "label" => msg_send![object, accessibilityLabel],
            "title" => msg_send![object, accessibilityTitle],
            _ => msg_send![object, accessibilityValue],
        }
    };
    value
        .and_then(|value| value.downcast::<NSString>().ok())
        .map(|value| value.to_string())
        .unwrap_or_default()
}

/// Every element below, with its parents first.
fn walk(object: &AnyObject, visit: &mut dyn FnMut(&AnyObject)) {
    // SAFETY: every element answers with an array or nil.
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
    on_main(move |main| {
        if let Some(button) = find(&panel(main, number), name) {
            // SAFETY: a setter of every element.
            let () = unsafe { msg_send![&*button, setAccessibilityFocused: true] };
        }
    });
    let focused = wait_until(Duration::from_secs(1), || {
        on_main(move |main| {
            // SAFETY: a getter of every element.
            find(&panel(main, number), name)
                .is_some_and(|button| unsafe { msg_send![&*button, isAccessibilityFocused] })
        })
    });
    check(
        "focus through accessibility",
        focused.is_some(),
        format!("after {focused:.1?}"),
    );
    true
}

fn window_view(_: &(), _: &mut Cx<()>) -> El {
    col().w_full().h_full().padding(24.0).child(
        el().key("save")
            .px(12.0)
            .h(24.0)
            .label("Save")
            .focusable(true)
            .on_press(|_: &mut ()| {
                SAVES.fetch_add(1, Relaxed);
            })
            .child(text("Save").a11y_hidden()),
    )
}

fn ordinary_window() {
    stage("open the window");
    let number = || {
        on_main(|main| {
            let windows = NSApplication::sharedApplication(main).windows();
            let mut visible = windows
                .iter()
                .filter(|window| window.isVisible() && window.title().to_string() == WINDOW);
            visible.next().map(|window| window.windowNumber())
        })
    };
    if wait_until(HANG, || number().is_some()).is_none() {
        return check("window", false, "not visible");
    }
    controls(number().expect("seen just now"), "Save", &SAVES);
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
    let spec = AppSpec::without_init(WINDOW, (320.0, 120.0), window_view);
    let app = App::new(AppSpec {
        families: ("system-ui", "ui-monospace"),
        ..spec
    })
    .accessory()
    .args([])
    .init(|| ());
    if arguments.iter().any(|argument| argument == "--window") {
        thread::spawn(|| {
            ordinary_window();
            process::exit(i32::from(FAILED.load(Relaxed)));
        });
        app.run();
        return;
    }
    let mut app = app.windowless();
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
