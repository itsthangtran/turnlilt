//! The live panel, the shortcut, the menu and Quit without a screen. AppKit needs the main thread, so
//! this runs without the test harness. Nobody sees a window. The outside journeys prove focus and
//! clicks.
#![allow(unsafe_code)] // asks for accessibility values as assistive technology does

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, Imp, Sel};
use objc2::{ClassType, Encoding, MainThreadMarker, RefEncode, ffi, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSEvent, NSMenuDelegate, NSMenuDidBeginTrackingNotification,
    NSMenuDidEndTrackingNotification, NSPanel, NSTextField, NSView, NSWindow,
};
use objc2_foundation::{
    NSArray, NSDate, NSDistributedNotificationCenter, NSNotificationCenter, NSPoint, NSRect,
    NSRunLoop, NSSize, NSString,
};
use rune::QuitResponse;
use turnlilt_app::app::{self, Command, Ui};
use turnlilt_app::controls::Icon;
use turnlilt_app::launch::LaunchOptions;
use turnlilt_app::meeting_text::{Controls, Glyph, Menu, Panel, Speech};
use turnlilt_app::panel_content::{
    Content, LISTENING, NO_VIETNAMESE, PREPARES, SIZES, StyleChange, WAITS,
};
use turnlilt_app::platform::{LivePanel, MenuState, Observation, StatusItem, Timer};
use turnlilt_app::sample_translation::LINES;
use turnlilt_core::caption::TranslationEvent;
use turnlilt_core::captions::{Caption, CaptionId, CaptionView, Captions, Vietnamese};
use turnlilt_core::session::{Generation, Source};
use turnlilt_core::transcript::{Segment, SegmentId, TranscriptView};
use turnlilt_core::{CaptionStyle, Core, Opacity, Presentation, TextSize};

const TESTS: [(&str, fn()); 23] = [
    (
        "the_panel_says_and_does_what_the_state_allows",
        the_panel_says_and_does_what_the_state_allows,
    ),
    (
        "a_long_sentence_shows_whole_in_every_size",
        a_long_sentence_shows_whole_in_every_size,
    ),
    (
        "the_panel_keeps_room_for_the_translation_and_has_a_limit",
        the_panel_keeps_room_for_the_translation_and_has_a_limit,
    ),
    (
        "a_translation_is_written_in_its_place_word_by_word",
        a_translation_is_written_in_its_place_word_by_word,
    ),
    (
        "scrolling_up_shows_the_meeting_and_nothing_moves_meanwhile",
        scrolling_up_shows_the_meeting_and_nothing_moves_meanwhile,
    ),
    (
        "a_sentence_that_a_pause_cut_joins_without_a_jump",
        a_sentence_that_a_pause_cut_joins_without_a_jump,
    ),
    (
        "a_message_moves_nothing_while_the_user_reads_back",
        a_message_moves_nothing_while_the_user_reads_back,
    ),
    (
        "the_history_works_without_a_pointer_and_ends_when_the_panel_hides",
        the_history_works_without_a_pointer_and_ends_when_the_panel_hides,
    ),
    (
        "the_panel_grows_with_the_text_size",
        the_panel_grows_with_the_text_size,
    ),
    (
        "the_buttons_for_the_captions_say_what_they_do",
        the_buttons_for_the_captions_say_what_they_do,
    ),
    (
        "only_the_user_focuses_a_button_of_the_panel",
        only_the_user_focuses_a_button_of_the_panel,
    ),
    (
        "the_first_click_counts_and_the_text_does_not_stop_a_drag",
        the_first_click_counts_and_the_text_does_not_stop_a_drag,
    ),
    (
        "a_drag_is_reported_once_when_the_button_is_released",
        a_drag_is_reported_once_when_the_button_is_released,
    ),
    ("the_shortcut_only_ever_hides", the_shortcut_only_ever_hides),
    (
        "a_new_keyboard_layout_is_heard_in_the_background",
        a_new_keyboard_layout_is_heard_in_the_background,
    ),
    (
        "reading_the_closed_menu_dismisses_nothing",
        reading_the_closed_menu_dismisses_nothing,
    ),
    (
        "closing_the_menu_dismisses_what_it_said_when_it_opened",
        closing_the_menu_dismisses_what_it_said_when_it_opened,
    ),
    (
        "no_command_moves_while_the_menu_is_open",
        no_command_moves_while_the_menu_is_open,
    ),
    (
        "a_closed_menu_forgets_what_changed_while_it_was_open",
        a_closed_menu_forgets_what_changed_while_it_was_open,
    ),
    (
        "a_menu_that_opens_again_at_once_is_whole",
        a_menu_that_opens_again_at_once_is_whole,
    ),
    (
        "a_late_command_does_the_same_as_its_usual_row",
        a_late_command_does_the_same_as_its_usual_row,
    ),
    (
        "a_closed_menu_has_all_its_spare_rows_again",
        a_closed_menu_has_all_its_spare_rows_again,
    ),
    (
        "quit_takes_open_windows_off_the_screen",
        quit_takes_open_windows_off_the_screen,
    ),
];

/// Prints what the test harness prints, because CI and `verify.sh` count the tests in it.
fn main() {
    println!("running {} tests", TESTS.len());
    let mut failed = 0;
    for (name, test) in TESTS {
        let passed = std::panic::catch_unwind(test).is_ok();
        println!("test {name} ... {}", if passed { "ok" } else { "FAILED" });
        failed += usize::from(!passed);
    }
    let word = if failed == 0 { "ok" } else { "FAILED" };
    let passed = TESTS.len() - failed;
    println!(
        "\ntest result: {word}. {passed} passed; {failed} failed; 0 ignored; 0 measured; 0 filtered out;"
    );
    std::process::exit(if failed == 0 { 0 } else { 101 });
}

/// The panel, and what it reported so far.
type Reported = Rc<RefCell<Vec<Command>>>;

fn panel(profile: &Path) -> (LivePanel, Reported) {
    let main = MainThreadMarker::new().expect("tests without the harness run on the main thread");
    let _app = NSApplication::sharedApplication(main);
    let core = Arc::new(Core::open(profile).unwrap());
    let commands = Reported::default();
    let seen = Rc::clone(&commands);
    let run = Rc::new(move |command| seen.borrow_mut().push(command));
    (LivePanel::new(main, core, run), commands)
}

/// A meeting that records and said these sentences, English and Vietnamese. The last two are live.
fn said(lines: &[(&str, Vietnamese)], speaking: &str) -> Content {
    let sentences = lines.iter().zip(1..).map(|((english, vietnamese), id)| {
        Arc::new(Caption {
            id: CaptionId {
                segment: SegmentId(id),
                sentence: 0,
            },
            joined: Vec::new(),
            english: (*english).into(),
            vietnamese: vietnamese.clone(),
        })
    });
    Content {
        context: String::new(),
        captions: CaptionView {
            sentences: sentences.collect(),
            live: lines.len().saturating_sub(2)..lines.len(),
            speaking: speaking.into(),
            translates: true,
            begun: true,
            ..CaptionView::default()
        },
        ..Content::default()
    }
}

fn whole(text: &str) -> Vietnamese {
    Vietnamese::Text(text.into())
}

/// While the translator loads.
fn loading() -> Content {
    Content {
        context: PREPARES.to_owned(),
        ..said(&[("Hello.", Vietnamese::Awaited)], "")
    }
}

fn sample_line(index: usize) -> Content {
    let (english, vietnamese) = LINES[index];
    said(&[(english, whole(vietnamese))], "")
}

/// So many sentences of a meeting, the sample lines again and again.
fn talk(count: usize) -> Content {
    let lines = LINES.iter().cycle().take(count);
    let lines: Vec<_> = lines.map(|(en, vi)| (*en, whole(vi))).collect();
    said(&lines, "So the next step")
}

fn sized(size: TextSize, content: Content) -> Content {
    let style = CaptionStyle {
        size,
        ..CaptionStyle::default()
    };
    Content { style, ..content }
}

const HIDE_AND_STOP: [&str; 2] = ["Hide Captions", "Stop Meeting"];
const ALL_BUTTONS: [&str; 7] = [
    "Earlier Sentences",
    "Smaller Text",
    "Larger Text",
    "Opacity, 100%",
    "Hide Vietnamese",
    HIDE_AND_STOP[0],
    HIDE_AND_STOP[1],
];

fn the_panel_says_and_does_what_the_state_allows() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, commands) = panel(profile.path());
    let window = panel.window();

    assert!(!window.canBecomeKeyWindow() && !window.canBecomeMainWindow());
    assert!(
        !window.canHide(),
        "closing Settings hides the app, but never the panel"
    );
    assert_eq!(window.title().to_string(), "Captions");

    let view = window.contentView().unwrap();
    // One row of English is 22 high and one of Vietnamese 29.
    let (row, start) = (29.0, 50.0 + 8.0);
    let hello = || ("Hello.", whole("Xin chào."));
    for (content, texts, height) in [
        (Content::default(), vec![LISTENING], 50.0),
        (said(&[], "Hello."), vec!["Hello."], start + 22.0),
        (loading(), vec![PREPARES, "Hello."], start + row),
        (said(&[hello()], ""), vec!["Xin chào."], start + row),
        (
            said(&[hello(), ("Yes.", whole("Vâng."))], "And now"),
            vec!["Xin chào.", "Vâng.", "And now"],
            start + row + 10.0 + row + 10.0 + 22.0,
        ),
        (
            said(&[hello(), ("Yes.", Vietnamese::None)], ""),
            vec!["Xin chào.", "Yes."],
            start + row + 10.0 + row,
        ),
    ] {
        let has_history = !content.captions.sentences.is_empty();
        panel.show(content);
        assert_eq!(panel.height(), height, "{texts:?}");
        let children = children(&view);
        assert_eq!(names(&children, "AXStaticText"), texts);
        let first = usize::from(!has_history);
        assert_eq!(names(&children, "AXButton"), ALL_BUTTONS[first..]);
    }

    let children = children(&view);
    let button = |name: &str| {
        let button = children
            .iter()
            .find(|child| text(child, "label") == name)
            .unwrap();
        Retained::clone(button).downcast::<NSView>().unwrap()
    };
    let (hide, stop) = (button("Hide Captions"), button("Stop Meeting"));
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
    assert!(panel.has_attention(), "Saved then stays longer");
    assert!(window.makeFirstResponder(None));
    assert!(!panel.has_attention());
    assert_eq!(hide.alphaValue(), 0.0);

    // How the meeting ended: a message, and Dismiss that is always there.
    panel.show(message("Saved", Icon::Done, Controls::Outcome));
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
    panel.show(message("Saving…", Icon::Busy, Controls::Saving));
    let children = self::children(&view);
    assert_eq!(names(&children, "AXButton"), ["Hide Captions"]);
    // A message needs the room of the other buttons, and captions go on below it.
    panel.show(Content {
        captions: sample_line(0).captions,
        ..message("Lost.", Icon::Warning, Controls::Meeting)
    });
    let children = self::children(&view);
    let texts = ["Lost.", LINES[0].1];
    assert_eq!(names(&children, "AXStaticText"), texts);
    let buttons = names(&children, "AXButton");
    assert_eq!(
        (buttons[0].as_str(), &buttons[1..]),
        (ALL_BUTTONS[0], &HIDE_AND_STOP.map(str::to_owned)[..])
    );
    assert!(!window.isVisible(), "a caption never reveals the panel");
}

fn message(words: &str, icon: Icon, controls: Controls) -> Content {
    Content {
        context: words.to_owned(),
        icon: Some(icon),
        controls,
        ..Content::default()
    }
}

fn text_fields(panel: &LivePanel) -> Vec<Retained<NSTextField>> {
    fn visit(view: &NSView, fields: &mut Vec<Retained<NSTextField>>) {
        for part in view.subviews() {
            if part.isHidden() {
                continue;
            }
            visit(&part, fields);
            fields.extend(
                part.downcast()
                    .ok()
                    .filter(|it: &Retained<NSTextField>| !it.stringValue().is_empty()),
            );
        }
    }
    let mut fields = Vec::new();
    visit(&panel.window().contentView().unwrap(), &mut fields);
    fields
}

/// Writes what the panel looks like, when `TURNLILT_PICTURES` names a folder. Nothing shows it.
fn picture(panel: &LivePanel, name: &str) {
    let Some(folder) = std::env::var_os("TURNLILT_PICTURES") else {
        return;
    };
    let view = panel.window().contentView().unwrap();
    for (look, appearance) in [
        ("light", "NSAppearanceNameAqua"),
        ("dark", "NSAppearanceNameDarkAqua"),
    ] {
        let file = Path::new(&folder).join(format!("panel-{name}-{look}.png"));
        let file = NSString::from_str(file.to_str().unwrap());
        let size = NSSize::new(panel.width(), panel.height());
        // SAFETY: plain methods of NSView, NSAppearance and NSBitmapImageRep with their documented
        // types. 4 is the type of a PNG.
        unsafe {
            let appearance: Option<Retained<AnyObject>> = msg_send![
                objc2::class!(NSAppearance),
                appearanceNamed: &*NSString::from_str(appearance)
            ];
            let () = msg_send![&view, setAppearance: appearance.as_deref()];
            view.setFrameSize(size);
            view.layoutSubtreeIfNeeded();
            let bounds = view.bounds();
            let image: Option<Retained<AnyObject>> =
                msg_send![&view, bitmapImageRepForCachingDisplayInRect: bounds];
            let image = image.unwrap();
            let () = msg_send![&view, cacheDisplayInRect: bounds, toBitmapImageRep: &*image];
            let none = objc2_foundation::NSDictionary::<NSString, AnyObject>::new();
            let data: Option<Retained<AnyObject>> =
                msg_send![&image, representationUsingType: 4_usize, properties: &*none];
            let written: bool = msg_send![&data.unwrap(), writeToFile: &*file, atomically: true];
            assert!(written);
            let () = msg_send![&view, setAppearance: None::<&AnyObject>];
        }
    }
}

/// The owner's trial: a long sentence lost its beginning.
fn a_long_sentence_shows_whole_in_every_size() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, _) = panel(profile.path());
    let (english, vietnamese) = LINES[2];
    for size in SIZES {
        let lines = [
            (LINES[1].0, whole(LINES[1].1)),
            (english, whole(vietnamese)),
        ];
        panel.show(sized(size, said(&lines, english)));
        let view = panel.window().contentView().unwrap();
        let read = names(&children(&view), "AXStaticText");
        assert_eq!(read, [LINES[1].1, vietnamese, english]);
        let drawn = text_fields(&panel);
        for (field, whole) in drawn.iter().zip([LINES[1].1, vietnamese, english]) {
            assert_eq!(
                field.stringValue().to_string(),
                whole,
                "without an ellipsis"
            );
            let size = field.frame().size;
            let cell = field.cell().unwrap();
            let bounds = NSRect::new(NSPoint::ZERO, NSSize::new(size.width, f64::MAX));
            assert!(cell.cellSizeForBounds(bounds).height <= size.height);
        }
        // Only what is being said is cut, to its newest rows.
        for field in &drawn[..2] {
            let stage = stage_of(field);
            let frame = field.frame();
            assert!(frame.origin.y >= 0.0, "{size:?}");
            assert!(frame.origin.y + frame.size.height <= stage.bounds().size.height);
        }
        let (field, clip) = (&drawn[2], stage_of(&drawn[2]));
        let (inner, outer) = (field.frame(), clip.bounds().size.height);
        assert!(inner.origin.y < 0.0 && inner.size.height > outer);
        assert_eq!(inner.origin.y + inner.size.height, outer, "its end shows");
        picture(&panel, &format!("long-{size:?}"));
    }
    // The journeys wait for these heights.
    panel.show(sample_line(0));
    assert_eq!(panel.height(), 116.0);
    let part = |index: usize| (LINES[index].0, Vietnamese::Partial("Nếu".into()));
    let done = |index: usize| (LINES[index].0, whole(LINES[index].1));
    for lines in [
        vec![part(1)],
        vec![done(1), part(2)],
        vec![done(1), done(2)],
    ] {
        panel.show(said(&lines, ""));
    }
    assert_eq!(panel.height(), 300.0);
}

/// Nothing jumps while a translation is being written, and the panel is not higher than the call can
/// bear.
fn the_panel_keeps_room_for_the_translation_and_has_a_limit() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, _) = panel(profile.path());
    let (english, vietnamese) = LINES[2];
    panel.show(said(&[(english, Vietnamese::Awaited)], ""));
    let height = panel.height();
    for end in [
        "Nếu",
        "Nếu orders-v2 giữ được dưới 250 ms ở p95 đến thứ Sáu,",
    ] {
        let part = Vietnamese::Partial(vietnamese[..end.len()].into());
        panel.show(said(&[(english, part)], ""));
        assert_eq!(panel.height(), height, "{end}");
    }
    picture(&panel, "partial");
    panel.show(said(&[(english, whole(vietnamese))], ""));
    assert!((height..=height + 29.0).contains(&panel.height()));

    // Vietnamese that is shorter than its English leaves room, but moves nothing.
    panel.show(sample_line(0));
    panel.show(said(&[(english, Vietnamese::Awaited)], ""));
    panel.show(said(&[(english, whole("Ngắn."))], ""));
    assert_eq!(panel.height(), height);

    let endless = "This never ends and ".repeat(60);
    panel.show(said(&[(&endless, whole(&endless))], "Newest words."));
    assert_eq!(panel.height(), 50.0 + 8.0 + 14.0 * 29.0);
    let fields = text_fields(&panel);
    let stage = stage_of(&fields[0]);
    let clip = stage_of(&fields[1]).frame();
    assert_eq!(clip.origin.y + clip.size.height, stage.bounds().size.height);
}

/// The order of a real sentence: English while it is said, then the Vietnamese as it is written, and
/// its end. All of it comes through the rules in the core.
fn a_translation_is_written_in_its_place_word_by_word() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, _) = panel(profile.path());
    let (mut captions, now) = (Captions::default(), Instant::now());
    captions.set_vietnamese(true);
    let mut segments = Vec::new();
    let mut say = |captions: &mut Captions, id: u64, text: &str, is_final| {
        segments.retain(|it: &Segment| it.id != SegmentId(id));
        segments.push(Segment {
            id: SegmentId(id),
            source: Source::SystemAudio,
            revision: 1 + u32::from(is_final),
            start_frame: id,
            end_frame: id + 1,
            start_ns: id.cast_signed() * 5_000_000_000, // a long pause between them
            end_ns: id.cast_signed() * 5_000_000_000,
            text: text.into(),
            language: None,
            is_final,
            at_pause: false,
        });
        let transcript = TranscriptView {
            segments: segments.clone(),
            ..TranscriptView::default()
        };
        captions.follow(Generation(1), Some(&transcript), now);
        captions.next_request().map(|request| request.line)
    };
    let show = |captions: &mut Captions| {
        let view = captions.view(true, now).0;
        panel.show(Content::new(
            view,
            CaptionStyle::default(),
            Panel {
                keeps_captions: true,
                microphone: true,
                ..Panel::default()
            },
        ));
        on_screen(&panel)
    };
    let text = LINES[1].1.into();
    let line = say(&mut captions, 1, LINES[1].0, true).unwrap();
    captions.hear(TranslationEvent::Translated { line, text }, now);
    let (english, vietnamese) = LINES[2];
    say(&mut captions, 2, &english[..60], false);
    show(&mut captions);
    picture(&panel, "order-1-said");
    let line = say(&mut captions, 2, english, true).unwrap();
    assert_eq!(
        show(&mut captions)[0].0,
        LINES[1].1,
        "still the one to read"
    );
    picture(&panel, "order-2-finished");
    let mut before = None;
    let ends = vietnamese.match_indices(' ').map(|(at, _)| at);
    for (number, end) in ends.enumerate() {
        let text = vietnamese[..end].into();
        captions.hear(TranslationEvent::Partial { line, text }, now);
        let shown = show(&mut captions);
        assert_eq!(shown[1].0, vietnamese[..end]);
        let places = (shown[0].clone(), shown[1].1, panel.height());
        assert_eq!(
            *before.get_or_insert(places.clone()),
            places,
            "it stands still"
        );
        if number == 5 || number == 20 {
            picture(&panel, &format!("order-3-part-{number:02}"));
        }
    }
    let text = vietnamese.into();
    captions.hear(TranslationEvent::Translated { line, text }, now);
    let shown = show(&mut captions);
    assert_eq!(shown[1].0, vietnamese);
    assert_eq!(
        (shown[0].clone(), shown[1].1, panel.height()),
        before.unwrap()
    );
    picture(&panel, "order-4-end");
}

fn stage_of(field: &NSTextField) -> Retained<NSView> {
    // SAFETY: the views live as long as the panel.
    unsafe { field.superview() }.unwrap()
}

fn button(panel: &LivePanel, name: &str) -> Option<Retained<NSView>> {
    let all = children(&panel.window().contentView().unwrap()).into_iter();
    let mut found = all.filter(|child| text(child, "label").starts_with(name));
    found.next().map(|it| it.downcast().unwrap())
}

fn press(panel: &LivePanel, name: &str) {
    let button = button(panel, name).unwrap_or_else(|| panic!("no button {name}"));
    // SAFETY: a button takes a press.
    assert!(unsafe { msg_send![&*button, accessibilityPerformPress] });
}

/// What VoiceOver reads and where it is on the screen.
fn on_screen(panel: &LivePanel) -> Vec<(String, f64)> {
    let fields = text_fields(panel).into_iter();
    fields
        .map(|it| (it.stringValue().to_string(), it.frame().origin.y))
        .collect()
}

fn scrolling_up_shows_the_meeting_and_nothing_moves_meanwhile() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, _) = panel(profile.path());
    let live = talk(9);
    panel.show(live.clone());
    let live_height = panel.height();
    wheel(&panel, -40, false);
    wheel(&panel, 40, true);
    wheel(&panel, 3, false);
    assert_eq!(panel.height(), live_height, "not the way back");
    wheel(&panel, 60, false);
    assert!(panel.height() > live_height);
    assert_eq!(button(&panel, "Smaller Text"), None);
    let shown = on_screen(&panel);
    assert!(
        shown
            .windows(2)
            .any(|it| it[0].0 == LINES[1].1 && it[1].0 == LINES[1].0)
    );
    picture(&panel, "history");

    // The meeting goes on: two more sentences, and one far above gets its Vietnamese.
    let height = panel.height();
    let mut later = talk(11);
    later.captions.speaking = "Something new".into();
    let first = Arc::make_mut(&mut later.captions.sentences[0]);
    first.vietnamese = Vietnamese::Awaited;
    panel.show(later.clone());
    assert_eq!((on_screen(&panel), panel.height()), (shown, height));
    let back = "Back to now · 2 new sentences";
    let view = panel.window().contentView().unwrap();
    let names = names(&children(&view), "AXButton");
    let expected = [
        "Earlier Sentences",
        "Later Sentences",
        HIDE_AND_STOP[0],
        HIDE_AND_STOP[1],
        back,
    ];
    assert_eq!(names, expected);
    assert_eq!(button(&panel, back).unwrap().alphaValue(), 1.0);
    picture(&panel, "history-new");

    // To the first sentence, which still waits.
    wheel(&panel, 100_000, false);
    let shown = on_screen(&panel);
    assert_eq!(shown[0], (LINES[0].0.to_owned(), 0.0));
    assert_eq!(shown[1].0, WAITS);
    picture(&panel, "history-start");
    let below = shown[2].clone();
    let first = Arc::make_mut(&mut later.captions.sentences[0]);
    first.vietnamese = whole(LINES[0].1);
    panel.show(later.clone());
    let shown = on_screen(&panel);
    assert_eq!(shown[0].0, LINES[0].1);
    assert_eq!(shown[2], below, "its room was kept");

    press(&panel, "Back to now");
    assert_eq!(on_screen(&panel).last().unwrap().0, "Something new");
    assert!(button(&panel, "Back to now").is_none());
    // The way down ends there too.
    wheel(&panel, 500, false);
    wheel(&panel, -100_000, false);
    assert!(button(&panel, "Back to now").is_none());

    // Without Vietnamese there is only English.
    later.style.vietnamese = false;
    later.captions.translates = false;
    panel.show(later.clone());
    wheel(&panel, 60, false);
    let shown = on_screen(&panel);
    assert!(
        shown
            .iter()
            .all(|it| LINES.iter().any(|line| line.0 == it.0))
    );
    picture(&panel, "history-english");
    // The history goes with the meeting.
    panel.show(message("Saved", Icon::Done, Controls::Outcome));
    assert_eq!((on_screen(&panel).len(), panel.height()), (1, 50.0));
    for size in SIZES {
        panel.show(sized(size, talk(9)));
        wheel(&panel, 60, false);
        panel.show(sized(size, talk(11)));
        picture(&panel, &format!("history-{size:?}"));
        press(&panel, "Back to now");
    }
}

/// The same meeting after this sentence became the end of the one before it.
fn joined(content: &Content, index: usize) -> Content {
    let mut content = content.clone();
    let sentences = &mut content.captions.sentences;
    let end = sentences.remove(index);
    let first = Arc::make_mut(&mut sentences[index - 1]);
    first.joined.push(end.id);
    first.english = format!("{} {}", first.english.as_str(), end.english.as_str()).into();
    let vietnamese = [&*first, &end].map(|it| it.translation().unwrap().as_str().to_owned());
    first.vietnamese = whole(&vietnamese.join(" "));
    let count = sentences.len();
    content.captions.live = count - 2..count;
    content
}

fn a_sentence_that_a_pause_cut_joins_without_a_jump() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, _) = panel(profile.path());
    // Each pair above, on and across the upper edge of the list.
    for (end, up) in (1..8).flat_map(|end| [60, 130, 200].map(|up| (end, up))) {
        let meeting = talk(9);
        panel.show(meeting.clone());
        wheel(&panel, up, false);
        let height = panel.height();
        let before = on_screen(&panel);
        panel.show(joined(&meeting, end));
        let after = on_screen(&panel);
        assert_eq!(after.last(), before.last(), "{end} {up}");
        assert_eq!(panel.height(), height);
        assert!(button(&panel, "Back to now").is_some());
        press(&panel, "Back to now");
    }

    // The live view: the first part stands until the translation of both is there.
    let first = (
        "We need one more person.",
        whole("Mình cần thêm một người nữa."),
    );
    let earlier = (LINES[1].0, whole(LINES[1].1));
    let rest = "Who knows both the old system and the new one.";
    let waits = said(&[earlier, first], rest);
    panel.show(waits.clone());
    picture(&panel, "joined-before");
    let mut both = waits;
    both.captions.speaking = "".into();
    let sentence = Arc::make_mut(&mut both.captions.sentences[1]);
    sentence.english =
        "We need one more person who knows both the old system and the new one.".into();
    sentence.vietnamese =
        whole("Mình cần thêm một người nữa biết cả hệ thống cũ lẫn hệ thống mới.");
    panel.show(both.clone());
    let shown = on_screen(&panel);
    assert_eq!(shown.len(), 2);
    assert!(shown[1].0.ends_with("hệ thống mới."));
    picture(&panel, "joined");
    wheel(&panel, 60, false);
    picture(&panel, "joined-history");
}

fn a_message_moves_nothing_while_the_user_reads_back() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, _) = panel(profile.path());
    // Where each text is in the panel.
    let places = || -> Vec<(String, f64)> {
        let mut fields = text_fields(&panel);
        // The message itself is not in the part with the captions.
        let view = panel.window().contentView().unwrap();
        fields.retain(|it| stage_of(it) != view);
        let place = |it: &Retained<NSTextField>| {
            let y = it.frame().origin.y + stage_of(it).frame().origin.y;
            (it.stringValue().to_string(), y)
        };
        fields.iter().map(place).collect()
    };
    panel.show(talk(9));
    wheel(&panel, 60, false);
    let (before, height) = (places(), panel.height());
    let long = "Vietnamese isn’t available. Captions go on in English. ".repeat(2);
    for words in ["Lost.", NO_VIETNAMESE, &long] {
        panel.show(Content {
            captions: talk(9).captions,
            ..message(words, Icon::Warning, Controls::Meeting)
        });
        let shown = places();
        assert!(
            shown.len() > 2 && shown.iter().all(|it| before.contains(it)),
            "{words}"
        );
        assert_eq!(panel.height(), height);
        picture(&panel, "history-message");
        panel.show(talk(9));
        assert_eq!(
            (places(), panel.height()),
            (before.clone(), height),
            "{words}"
        );
    }

    // One that is higher than a short history gives all of its room back.
    let short = || sized(TextSize::S, sample_line(0));
    panel.show(message("Saved", Icon::Done, Controls::Outcome));
    panel.show(short());
    wheel(&panel, 60, false);
    let (before, height) = (places(), panel.height());
    panel.show(Content {
        captions: short().captions,
        style: short().style,
        ..message(&long.repeat(3), Icon::Warning, Controls::Meeting)
    });
    assert!(panel.height() > height);
    panel.show(short());
    assert_eq!((places(), panel.height()), (before, height));
}

fn the_history_works_without_a_pointer_and_ends_when_the_panel_hides() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, commands) = panel(profile.path());
    let window = panel.window();
    window.setAlphaValue(0.0); // nobody sees this test
    panel.render(Presentation::Visible, talk(30), 1);
    let is_back = || button(&panel, "Back to now").is_none();
    let live = on_screen(&panel);
    press(&panel, "Earlier Sentences");
    assert!(!is_back());
    assert_eq!(window.frame().size.height, panel.height());
    let first = on_screen(&panel);
    press(&panel, "Earlier Sentences");
    assert_ne!(on_screen(&panel), first);
    let later = button(&panel, "Later Sentences").unwrap();
    assert!(window.makeFirstResponder(Some(&later)));
    for _ in 0..3 {
        if !is_back() {
            press(&panel, "Later Sentences");
        }
    }
    assert!(is_back() && on_screen(&panel) == live);
    assert!(
        panel.has_attention(),
        "the focus goes to a button that is there"
    );
    assert!(window.makeFirstResponder(None));

    for hidden in [Presentation::HiddenByUser, Presentation::HiddenForSharing] {
        press(&panel, "Earlier Sentences");
        panel.render(hidden, talk(30), 1);
        assert!(is_back());
        panel.render(Presentation::Visible, talk(30), 1);
        assert_eq!(
            on_screen(&panel),
            live,
            "it comes back with what is said now"
        );
    }
    assert!(!window.canBecomeKeyWindow());
    let hovers = |it: &Command| matches!(it, Command::Attention);
    assert!(
        commands.borrow().iter().all(hovers),
        "nothing else happened"
    );
}

#[repr(C)]
struct CGEvent {
    _private: [u8; 0],
}

// SAFETY: the name of the type in Apple's headers.
unsafe impl RefEncode for CGEvent {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("__CGEvent", &[]));
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventCreateScrollWheelEvent2(
        source: *const c_void,
        units: u32,
        wheels: u32,
        first: i32,
        second: i32,
        third: i32,
    ) -> *mut CGEvent;
    fn CGEventSetIntegerValueField(event: *mut CGEvent, field: u32, value: i64);
    fn CFRelease(object: *mut CGEvent);
}

/// What macOS sends when the user scrolls by so many points over the panel, or when the movement
/// goes on by itself after that.
fn wheel(panel: &LivePanel, points: i32, goes_on: bool) {
    let view = panel.window().contentView().unwrap();
    // The event goes to the view under the pointer first.
    view.layoutSubtreeIfNeeded();
    let target = view.hitTest(NSPoint::new(120.0, 70.0)).unwrap_or(view);
    // SAFETY: an event in points, 0, with one wheel, sent and released here. Field 123 says that a
    // movement goes on, and 2 is the value for that.
    unsafe {
        let event = CGEventCreateScrollWheelEvent2(ptr::null(), 0, 1, points, 0, 0);
        assert!(!event.is_null());
        if goes_on {
            CGEventSetIntegerValueField(event, 123, 2);
        }
        let shown: Option<Retained<NSEvent>> = msg_send![NSEvent::class(), eventWithCGEvent: event];
        target.scrollWheel(&shown.unwrap());
        CFRelease(event);
    }
}

fn the_panel_grows_with_the_text_size() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, _) = panel(profile.path());
    let mut sizes = Vec::new();
    for size in SIZES {
        let lines = [("Hello.", whole("Xin chào.")), ("Yes.", whole("Vâng."))];
        let content = sized(size, said(&lines, "And now"));
        panel.window().setAlphaValue(0.0); // nobody sees this test
        panel.render(Presentation::Visible, content, 1);
        picture(&panel, &format!("size-{size:?}"));
        sizes.push((panel.window().frame().size.width, panel.height()));
        assert_eq!(panel.window().frame().size.height, panel.height());
    }
    let expected = [
        (380.0, 146.0),
        (440.0, 158.0),
        (500.0, 172.0),
        (560.0, 190.0),
    ];
    assert_eq!(sizes, expected);
}

fn the_buttons_for_the_captions_say_what_they_do() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, commands) = panel(profile.path());
    let view = panel.window().contentView().unwrap();
    panel.show(sample_line(0));
    view.setFrameSize(NSSize::new(440.0, panel.height()));
    view.layoutSubtreeIfNeeded();
    picture(&panel, "line");
    panel.show(loading());
    picture(&panel, "loading");
    panel.show(sample_line(0));
    let buttons = || {
        let all = children(&view).into_iter();
        let buttons = all.filter(|child| text(child, "role") == "AXButton");
        let buttons = buttons.map(|it| it.downcast::<NSView>().unwrap());
        buttons.collect::<Vec<_>>()
    };
    for button in &buttons()[1..5] {
        // SAFETY: a button takes a press.
        assert!(unsafe { msg_send![&**button, accessibilityPerformPress] });
    }
    let changes = [
        StyleChange::Smaller,
        StyleChange::Larger,
        StyleChange::NextOpacity,
        StyleChange::Vietnamese,
    ];
    assert_eq!(*commands.borrow(), changes.map(Command::ChangeStyle));
    // None of them covers another one, also in the narrowest panel.
    let narrow = CaptionStyle {
        size: TextSize::S,
        opacity: Opacity::Percent80,
        vietnamese: false,
    };
    panel.show(Content {
        style: narrow,
        microphone: true,
        ..said(&[("Hello.", Vietnamese::None)], "")
    });
    view.setFrameSize(NSSize::new(380.0, panel.height()));
    view.layoutSubtreeIfNeeded();
    let shown = buttons();
    let names = names(&children(&view), "AXButton");
    assert_eq!(names[3..5], ["Opacity, 80%", "Show Vietnamese"]);
    let left = shown.first().unwrap().frame().origin.x;
    assert!(left >= 18.0, "the first one starts at {left}");
    for pair in shown.windows(2) {
        let end = pair[0].frame().origin.x + pair[0].frame().size.width;
        // AppKit's frame has a margin around what it draws.
        assert!(end <= pair[1].frame().origin.x + 14.0);
    }
    // SAFETY: a plain getter of NSControl.
    let enabled = |view: &NSView| -> bool { unsafe { msg_send![view, isEnabled] } };
    assert!(!enabled(&shown[1]) && enabled(&shown[2]));
}

/// With "Keyboard navigation" on, buttons can take the focus, and AppKit gives it to the first one
/// that accepts it when a window appears. No process can turn that on for itself alone, so this test
/// does both in place of AppKit.
fn only_the_user_focuses_a_button_of_the_panel() {
    static IS_ON: AtomicBool = AtomicBool::new(true);
    type Getter = extern "C-unwind" fn(&NSView, Sel) -> Bool;
    type Action = extern "C-unwind" fn(&NSWindow, Sel);
    extern "C-unwind" fn can_become_key_view(view: &NSView, _: Sel) -> Bool {
        let shown = !view.isHiddenOrHasHiddenAncestor();
        Bool::new(IS_ON.load(Ordering::Relaxed) && view.acceptsFirstResponder() && shown)
    }
    extern "C-unwind" fn order_front(window: &NSWindow, _: Sel) {
        // SAFETY: the same method of the superclass.
        unsafe {
            let () = msg_send![super(window, NSPanel::class()), orderFrontRegardless];
        }
        if IS_ON.load(Ordering::Relaxed) {
            window.selectNextKeyView(None);
        }
    }

    let profile = tempfile::tempdir().unwrap();
    let (panel, _) = panel(profile.path());
    let window = panel.window();
    window.setAlphaValue(0.0); // nobody sees this test
    let shown = sample_line(0);
    panel.show(shown.clone());
    let hide = children(&window.contentView().unwrap())
        .into_iter()
        .find(|child| text(child, "label") == "Hide Captions")
        .unwrap();
    // SAFETY: the functions have the signatures of the methods that they override.
    let added = unsafe {
        let getter = std::mem::transmute::<Getter, Imp>(can_become_key_view);
        let action = std::mem::transmute::<Action, Imp>(order_front);
        let (button, panel) = (hide.class(), AnyObject::class(window));
        [
            ffi::class_addMethod(
                ptr::from_ref(button).cast_mut(),
                sel!(canBecomeKeyView),
                getter,
                c"B@:".as_ptr(),
            ),
            ffi::class_addMethod(
                ptr::from_ref(panel).cast_mut(),
                sel!(orderFrontRegardless),
                action,
                c"v@:".as_ptr(),
            ),
        ]
    };
    assert!(added.iter().all(|added| added.as_bool()));
    let hide = hide.downcast::<NSView>().unwrap();

    for appearance in 1..=2 {
        panel.render(Presentation::Visible, shown.clone(), appearance);
        assert!(window.isVisible());
        assert!(!panel.has_attention(), "appearance {appearance}");
        assert_eq!(hide.alphaValue(), 0.0);
        window.selectNextKeyView(None);
        assert!(panel.has_attention(), "the user reaches the buttons");
        if appearance == 1 {
            run_loop(0.3); // the buttons fade in
            picture(&panel, "buttons");
        }
        panel.render(Presentation::HiddenByUser, shown.clone(), appearance);
        assert!(!window.isVisible() && !panel.has_attention());
    }
    let saved = message("Saved", Icon::Done, Controls::Outcome);
    panel.render(Presentation::Visible, saved, 3);
    assert!(!panel.has_attention(), "Saved leaves by itself");
    window.selectNextKeyView(None);
    assert!(panel.has_attention(), "and waits for a user on Dismiss");
    IS_ON.store(false, Ordering::Relaxed);
}

fn the_first_click_counts_and_the_text_does_not_stop_a_drag() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, _) = panel(profile.path());
    panel.show(sample_line(2));
    let view = panel.window().contentView().unwrap();
    view.layoutSubtreeIfNeeded();
    let buttons = children(&view)
        .into_iter()
        .filter(|child| text(child, "role") == "AXButton");
    for button in buttons {
        let button = button.downcast::<NSView>().unwrap();
        assert!(button.acceptsFirstMouse(None));
    }
    // AppKit starts a drag from any view that allows it.
    assert!(panel.window().isMovableByWindowBackground());
    let mut y = 4.0;
    while y < view.bounds().size.height {
        let hit = view.hitTest(NSPoint::new(30.0, y)).unwrap();
        assert!(hit.mouseDownCanMoveWindow(), "{hit:?} at {y}");
        y += 12.0;
    }
}

fn a_drag_is_reported_once_when_the_button_is_released() {
    static IS_DOWN: AtomicBool = AtomicBool::new(true);
    let profile = tempfile::tempdir().unwrap();
    let (panel, commands) = panel(profile.path());
    panel.use_mouse(|| IS_DOWN.load(Ordering::Relaxed));
    for step in 1..=3 {
        let place = NSPoint::new(200.0 + 20.0 * f64::from(step), 200.0);
        panel.window().setFrameOrigin(place);
        run_loop(0.03);
    }
    assert_eq!(*commands.borrow(), [], "nothing is saved during the drag");
    IS_DOWN.store(false, Ordering::Relaxed);
    for _ in 0..100 {
        run_loop(0.01);
    }
    assert_eq!(*commands.borrow(), [Command::PanelMoved]);
    // Without the button it is macOS that moves the panel, and nothing is saved.
    panel.window().setFrameOrigin(NSPoint::new(300.0, 200.0));
    run_loop(0.1);
    assert_eq!(commands.borrow().len(), 1);
}

fn the_shortcut_only_ever_hides() {
    let main = MainThreadMarker::new().unwrap();
    let commands = Reported::default();
    let seen = Rc::clone(&commands);
    let shortcut = app::hide_shortcut(main, move |command| seen.borrow_mut().push(command));
    for presses in 1..=3 {
        press_hot_key();
        assert_eq!(*commands.borrow(), vec![Command::Hide; presses]);
    }
    drop(shortcut);
    press_hot_key();
    assert_eq!(commands.borrow().len(), 3);
}

/// macOS tells every app in this way that the layout changed. The test has a name of its own, so
/// that no other app hears of a change that did not happen.
fn a_new_keyboard_layout_is_heard_in_the_background() {
    let main = MainThreadMarker::new().unwrap();
    let _app = NSApplication::sharedApplication(main);
    let name = NSString::from_str(&format!("turnlilt-test-{}", std::process::id()));
    let heard = Rc::new(Cell::new(0));
    let count = Rc::clone(&heard);
    let observation = Observation::of_other_apps(main, &name, move || count.set(count.get() + 1));
    let center = NSDistributedNotificationCenter::defaultCenter();
    // SAFETY: a notification with a name and nothing else.
    let post = || unsafe { center.postNotificationName_object(&name, None) };
    // AppKit does this when an app that was active goes to the background.
    center.setSuspended(true);
    post();
    let deadline = Instant::now() + Duration::from_secs(10);
    while heard.get() == 0 && Instant::now() < deadline {
        run_loop(0.05);
    }
    let in_background = heard.get();
    drop(observation);
    post();
    run_loop(0.2);
    center.setSuspended(false);
    assert_eq!(in_background, 1);
    assert_eq!(heard.get(), 1, "nothing arrives after the end");
}

/// The menu bar item, and what it asked for so far.
fn status_item() -> (StatusItem, Reported) {
    let main = MainThreadMarker::new().unwrap();
    let _app = NSApplication::sharedApplication(main);
    let commands = Reported::default();
    let seen = Rc::clone(&commands);
    let item = StatusItem::new(main, move |command| seen.borrow_mut().push(command));
    (item, commands)
}

/// Shows how a meeting ended, or a menu without an ending.
fn show_ending(item: &StatusItem, revision: u64, outcome: Option<&str>, offers_dismiss: bool) {
    let meeting = Menu {
        outcome: outcome.map(str::to_owned),
        offers_dismiss,
        ..Menu::default()
    };
    item.render(&MenuState {
        meeting: &meeting,
        revision,
        glyph: &Glyph::default(),
        next: None,
        has_note: false,
        earlier: &Default::default(),
        presentation: Presentation::NoMeeting,
        shortcut: None,
        fix_path: None,
        problem: None,
        is_open: true,
    });
}

fn dismissed(commands: &Reported) -> Vec<Command> {
    let commands = commands.take().into_iter();
    commands
        .filter(|command| matches!(command, Command::Dismiss(_)))
        .collect()
}

/// VoiceOver reads the menu like this, and so do apps that search menus. AppKit then tells the
/// delegate that the menu opened and closed, although the user sees nothing.
fn reading_the_closed_menu_dismisses_nothing() {
    let (item, commands) = status_item();
    show_ending(&item, 9, Some("Saved · under 1 min"), false);
    // SAFETY: a menu answers with an array or nil.
    let lines: Option<Retained<NSArray<AnyObject>>> =
        unsafe { msg_send![item.menu(), accessibilityChildren] };
    assert!(lines.is_some_and(|lines| lines.count() > 0));
    assert_eq!(
        *commands.borrow(),
        [Command::MenuOpens, Command::MenuCloses],
        "AppKit acts as if the menu had opened, and nothing is dismissed"
    );
}

/// What AppKit tells about a menu that the user opens on the screen.
fn open_menu(item: &StatusItem) {
    let center = NSNotificationCenter::defaultCenter();
    // SAFETY: AppKit posts it on the main thread as here.
    unsafe {
        center.postNotificationName_object(NSMenuDidBeginTrackingNotification, Some(item.menu()));
    }
}

fn close_menu(item: &StatusItem) {
    if let Some(delegate) = item.menu().delegate() {
        delegate.menuDidClose(item.menu());
    }
    let center = NSNotificationCenter::defaultCenter();
    // SAFETY: as above.
    unsafe {
        center.postNotificationName_object(NSMenuDidEndTrackingNotification, Some(item.menu()));
    }
}

/// The visible rows: title, where the row starts, and whether it can be chosen. AppKit gives a row
/// without a view one fixed height.
fn menu_rows(item: &StatusItem) -> Vec<(String, f64, bool)> {
    let mut y = 0.0;
    let items = item.menu().itemArray();
    let visible = items.iter().filter(|it| !it.isHidden());
    visible
        .map(|it| {
            let row = (it.title().to_string(), y, it.isEnabled());
            y += it.view().map_or(22.0, |view| view.frame().size.height);
            row
        })
        .collect()
}

fn show_menu(item: &StatusItem, meeting: &Menu, problem: Option<&str>) {
    let presentation = if meeting.offers_stop {
        Presentation::Visible
    } else {
        Presentation::NoMeeting
    };
    item.render(&MenuState {
        meeting,
        revision: 1,
        glyph: &Glyph::default(),
        next: None,
        has_note: false,
        earlier: &Default::default(),
        presentation,
        shortcut: None,
        fix_path: None,
        problem,
        is_open: true,
    });
}

/// No meeting, and what the menu says about the transcript.
fn idle(speech: Option<&str>) -> Menu {
    Menu {
        offers_start: true,
        speech: speech.map(|words| Speech {
            words: words.to_owned(),
            is_warning: false,
        }),
        ..Menu::default()
    }
}

fn recording() -> Menu {
    Menu {
        header: Some("Recording · 12 min".to_owned()),
        offers_stop: true,
        ..Menu::default()
    }
}

/// A command that went while the menu was open works again when it is needed, and a menu that opens
/// again at once has its usual rows.
fn a_closed_menu_forgets_what_changed_while_it_was_open() {
    let (item, _) = status_item();
    let works = |title: &str| {
        let row = menu_rows(&item).into_iter().find(|it| it.0 == title);
        row.is_some_and(|it| it.2)
    };
    for (first, then, command) in [
        (recording(), idle(None), "Stop Meeting"),
        (idle(None), recording(), "Start Meeting"),
    ] {
        show_menu(&item, &first, None);
        assert!(works(command));
        open_menu(&item);
        show_menu(&item, &then, None);
        assert!(!works(command), "{command} has nothing to do");
        close_menu(&item);
        due_timers_ran();
        show_menu(&item, &first, None);
        assert!(works(command), "{command} works again");
    }

    let line = LOADING;
    show_menu(&item, &idle(None), None);
    let usual = menu_rows(&item);
    show_menu(&item, &idle(Some(line)), None);
    open_menu(&item);
    show_menu(&item, &idle(None), None);
    assert_ne!(menu_rows(&item), usual, "the line leaves its room");
    close_menu(&item);
    open_menu(&item);
    assert_eq!(menu_rows(&item), usual, "before the event loop ran");
    due_timers_ran();
    assert_eq!(menu_rows(&item), usual);
    close_menu(&item);
}

const LOADING: &str = "Getting the transcript ready…";
const LONG: &str = "Turnlilt can’t transcribe on this Mac right now. Nothing of a meeting would be \
                    kept, because Keep Audio is off.";

/// On a slow Mac the user can open the menu again before the timer that tidies it has fired.
fn a_menu_that_opens_again_at_once_is_whole() {
    let (item, _) = status_item();
    let (never_opened, _) = status_item();
    let whole = |meeting: &Menu, problem| {
        show_menu(&never_opened, meeting, problem);
        menu_rows(&never_opened)
    };
    let (none, short, tall) = (idle(None), idle(Some(LOADING)), idle(Some(LONG)));
    let records = recording();
    for (name, first, then) in [
        ("a line went", &short, vec![&none]),
        ("a line came", &none, vec![&short]),
        ("a line grew", &short, vec![&tall]),
        ("a line grew and went", &short, vec![&tall, &none]),
        (
            "a line went and came back",
            &tall,
            vec![&none, &short, &none, &tall],
        ),
        ("a meeting started", &short, vec![&records]),
        ("a meeting ended", &records, vec![&tall]),
        ("a meeting started and ended", &none, vec![&records, &none]),
    ] {
        for shows_while_closed in [false, true] {
            show_menu(&item, first, None);
            open_menu(&item);
            for &state in &then {
                show_menu(&item, state, Some("A problem"));
            }
            close_menu(&item);
            let mut last = whole(then.last().unwrap(), Some("A problem"));
            if shows_while_closed {
                show_menu(&item, first, None);
                last = whole(first, None);
            }
            open_menu(&item);
            assert_eq!(menu_rows(&item), last, "{name}: opened before the timer");
            due_timers_ran();
            assert_eq!(menu_rows(&item), last, "{name}: the timer moved something");
            // The timer of the first closing must not end the protection of the open menu.
            show_menu(&item, &records, None);
            show_menu(&item, &tall, None);
            for (row, was) in menu_rows(&item).iter().zip(&last) {
                assert_eq!(row.1, was.1, "{name}: a row moved after the timer");
            }
            close_menu(&item);
            due_timers_ran();
            let expected = whole(&tall, None);
            assert_eq!(menu_rows(&item), expected, "{name}: closed again");
        }
    }
}

fn a_late_command_does_the_same_as_its_usual_row() {
    let (item, commands) = status_item();
    show_menu(&item, &idle(None), None);
    open_menu(&item);
    show_menu(&item, &recording(), None);
    let items = item.menu().itemArray();
    for title in ["Stop Meeting", "Hide Captions"] {
        let same = items.iter().filter(|it| it.title().to_string() == title);
        let (late, usual): (Vec<_>, Vec<_>) = same.partition(|it| !it.isHidden());
        let ([late], [usual]) = (&late[..], &usual[..]) else {
            panic!("{title}: one row on the screen and one that waits");
        };
        assert!(late.isEnabled() && late.action().is_some(), "{title}");
        assert_eq!(late.action(), usual.action(), "{title}");
        assert_eq!(late.tag(), usual.tag(), "{title}");
        let targets = [late.target(), usual.target()];
        let [late, usual] = targets.map(|it| it.as_deref().map(ptr::from_ref));
        assert!(late.is_some() && late == usual, "{title}: the target");
    }
    let index = |title: &str| {
        let mut all = items.iter();
        let found = all.position(|it| !it.isHidden() && it.title().to_string() == title);
        found.unwrap() as isize
    };
    commands.take();
    // What AppKit does when the user chooses the row.
    item.menu()
        .performActionForItemAtIndex(index("Stop Meeting"));
    assert_eq!(commands.take(), [Command::Stop]);
    close_menu(&item);
    due_timers_ran();
}

fn a_closed_menu_has_all_its_spare_rows_again() {
    let (item, _) = status_item();
    show_menu(&item, &idle(None), None);
    for opening in 1..=3 {
        open_menu(&item);
        show_menu(&item, &idle(Some(LOADING)), None);
        let titles = menu_rows(&item).into_iter().map(|it| it.0);
        let below = titles.skip_while(|it| it != "Quit Turnlilt").nth(1);
        assert_eq!(below.as_deref(), Some(LOADING), "opening {opening}");
        // Each change of height takes another row, until there are none left.
        for change in 0..40 {
            let words = if change % 2 == 0 { LONG } else { LOADING };
            show_menu(&item, &idle(Some(words)), None);
        }
        show_menu(&item, &idle(None), None);
        close_menu(&item);
        due_timers_ran();
    }
}

fn no_command_moves_while_the_menu_is_open() {
    let (item, _) = status_item();
    let show = |meeting: Menu, problem| show_menu(&item, &meeting, problem);
    let (loading, long) = (LOADING, LONG);
    let titles = || -> Vec<String> { menu_rows(&item).into_iter().map(|it| it.0).collect() };
    let find = |title: &str| menu_rows(&item).into_iter().find(|it| it.0 == title);

    // Each time the menu opens in the first state and gets the others while it is open.
    let speech = || vec![idle(Some(loading)), idle(None), idle(Some(long))];
    let grows = || vec![idle(Some(loading)), idle(Some(long)), idle(None)];
    let comes = || {
        vec![
            idle(None),
            idle(Some(loading)),
            idle(None),
            idle(Some(loading)),
        ]
    };
    let ends = || vec![recording(), idle(Some(loading)), recording()];
    let starts = || vec![idle(Some(loading)), recording(), idle(None)];
    for (name, states) in [
        ("a line goes", speech()),
        ("a tall line goes", vec![idle(Some(long)), idle(None)]),
        ("a line grows", grows()),
        ("a line comes", comes()),
        ("a meeting ends", ends()),
        ("a meeting starts", starts()),
    ] {
        let mut states = states.into_iter();
        show(states.next().unwrap(), None);
        open_menu(&item);
        let mut before = menu_rows(&item);
        let items = item.menu().itemArray();
        for state in states.by_ref() {
            let (says, stops) = (state.speech.clone(), state.offers_stop);
            show(state, None);
            let now = menu_rows(&item);
            for (row, was) in now.iter().zip(&before) {
                assert_eq!(row.1, was.1, "{name}: a row moved");
                assert!(
                    row.0 == was.0
                        || was.0.starts_with("Recording")
                        || was.0.is_empty()
                        || row.0.is_empty(),
                    "{name}: {} became {}",
                    was.0,
                    row.0
                );
            }
            assert!(now.len() >= before.len(), "{name}: the rows below moved up");
            // AppKit draws wrong titles when the open menu gains, loses or moves an item.
            assert_eq!(item.menu().itemArray(), items, "{name}");
            for words in [loading, long] {
                let expected = says.as_ref().is_some_and(|it| it.words == words);
                assert_eq!(find(words).is_some(), expected, "{name}: {words}");
            }
            for (command, works) in [("Stop Meeting", stops), ("Start Meeting", !stops)] {
                let row = find(command);
                assert_eq!(row.is_some_and(|it| it.2), works, "{name}: {command}");
            }
            before = now;
        }
        close_menu(&item);
        due_timers_ran();
        let closed = titles();
        assert_eq!(closed.last().unwrap(), "Quit Turnlilt", "{name}");
        let is_empty = closed.iter().filter(|it| it.is_empty());
        assert_eq!(
            is_empty.count(),
            2,
            "{name}: only the separators: {closed:?}"
        );
    }

    // Closed again, the menu has what the last state says, in the usual order.
    show(idle(Some(loading)), None);
    open_menu(&item);
    show(idle(Some(long)), Some("A problem"));
    close_menu(&item);
    due_timers_ran();
    let expected = [
        "A problem",
        "Start Meeting",
        "No Folder",
        long,
        "",
        "Open Turnlilt",
        "Settings…",
        "",
        "Quit Turnlilt",
    ];
    assert_eq!(titles(), expected);
}

fn closing_the_menu_dismisses_what_it_said_when_it_opened() {
    let (item, commands) = status_item();
    let (open, close) = (|| open_menu(&item), || close_menu(&item));
    let saved = Some("Saved · under 1 min");

    show_ending(&item, 1, None, false);
    open();
    show_ending(&item, 2, saved, false);
    close();
    assert_eq!(dismissed(&commands), [], "it came while the menu was open");

    open();
    show_ending(&item, 3, saved, false);
    close();
    assert_eq!(
        dismissed(&commands),
        [Command::Dismiss(2)],
        "the user read the ending of state 2, not one that came later"
    );
    close();
    assert_eq!(dismissed(&commands), [], "once is enough");

    show_ending(&item, 4, Some("Transcript stops at 14:05"), true);
    open();
    close();
    assert_eq!(dismissed(&commands), [], "a warning waits for Dismiss");
}

fn quit_takes_open_windows_off_the_screen() {
    let main = MainThreadMarker::new().unwrap();
    let app = NSApplication::sharedApplication(main);
    // SAFETY: the test keeps the window, so closing must not release it as well.
    let window = unsafe {
        let window = NSWindow::new(main);
        window.setReleasedWhenClosed(false);
        window
    };
    window.setAlphaValue(0.0); // nobody sees this test
    window.orderFrontRegardless();
    assert!(window.isVisible() && app.windows().containsObject(&window));
    let options = LaunchOptions {
        profile: PathBuf::new(),
        sound: turnlilt_app::launch::Sound::None,
    };
    assert_eq!(Ui::new(options).quit(), QuitResponse::Quit);
    assert!(!window.isVisible());
}

/// Returns once every timer that is due now has fired, however slow the Mac is.
fn due_timers_ran() {
    let main = MainThreadMarker::new().unwrap();
    let fired = Rc::new(Cell::new(false));
    let last = Rc::clone(&fired);
    let _timer = Timer::after(main, Duration::ZERO, move || last.set(true));
    let late = Instant::now() + Duration::from_secs(30);
    while !fired.get() {
        assert!(Instant::now() < late, "the event loop fires no timer");
        run_loop(0.01);
    }
}

fn run_loop(seconds: f64) {
    let end = NSDate::dateWithTimeIntervalSinceNow(seconds);
    NSRunLoop::currentRunLoop().runUntilDate(&end);
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn CreateEvent(
        allocator: *const c_void,
        class: u32,
        kind: u32,
        time: f64,
        attributes: u32,
        event: *mut *mut c_void,
    ) -> i32;
    fn SendEventToEventTarget(event: *mut c_void, target: *mut c_void) -> i32;
    fn GetApplicationEventTarget() -> *mut c_void;
    fn ReleaseEvent(event: *mut c_void);
}

/// What macOS sends for a press of a registered shortcut.
fn press_hot_key() {
    let mut event = ptr::null_mut();
    // SAFETY: kEventHotKeyPressed, created, sent and released here on the main thread.
    unsafe {
        let class = u32::from_be_bytes(*b"keyb");
        assert_eq!(CreateEvent(ptr::null(), class, 5, 0.0, 0, &mut event), 0);
        SendEventToEventTarget(event, GetApplicationEventTarget());
        ReleaseEvent(event);
    }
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
