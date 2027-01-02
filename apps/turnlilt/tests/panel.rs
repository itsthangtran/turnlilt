#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, Imp, Sel};
use objc2::{
    ClassType, Encoding, MainThreadMarker, MainThreadOnly, RefEncode, define_class, ffi, msg_send,
    sel,
};
use objc2_app_kit::{
    NSApplication, NSControlStateValueOn, NSEvent, NSMenu, NSMenuDidBeginTrackingNotification,
    NSMenuDidEndTrackingNotification, NSMenuItem, NSPanel, NSTextField, NSView, NSWindow,
    NSWindowAnimationBehavior, NSWorkspace,
};
use objc2_core_graphics::CGColor;
use objc2_foundation::{
    NSArray, NSDate, NSDistributedNotificationCenter, NSNotificationCenter, NSPoint, NSRect,
    NSRunLoop, NSRunLoopCommonModes, NSSize, NSString, NSTimer,
};
use rune::QuitResponse;
use turnlilt_app::app::{self, Command, Ui};
use turnlilt_app::controls::Icon;
use turnlilt_app::launch::LaunchOptions;
use turnlilt_app::meeting_text::{Controls, Glyph, Menu, Panel, Speech};
use turnlilt_app::messages::HIDDEN_FOR_SHARING;
use turnlilt_app::panel_content::{
    AnswerAction, AnswerCard, Content, LISTENING, NO_VIETNAMESE, PREPARES, SIZES, WAITS,
};
use turnlilt_app::platform::{LivePanel, MenuState, Observation, StatusItem};
use turnlilt_app::project_choice::ProjectChoice;
use turnlilt_app::sample_translation::LINES;
use turnlilt_core::UserText;
use turnlilt_core::answers::{
    AnswerProblem, AnswerView, Certainty, Delivery, Facts, Proof, SpeakingStyle, Wording,
};
use turnlilt_core::caption::TranslationEvent;
use turnlilt_core::captions::{Caption, CaptionId, CaptionView, Captions, Vietnamese};
use turnlilt_core::notes::ProjectId;
use turnlilt_core::session::{Generation, Source};
use turnlilt_core::transcript::{Segment, SegmentId, TranscriptView};
use turnlilt_core::{CaptionStyle, Core, Opacity, Presentation, TextSize};

const TESTS: [(&str, fn()); 39] = [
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
        "voiceover_keeps_its_place_while_the_words_change",
        voiceover_keeps_its_place_while_the_words_change,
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
        "a_changed_setting_shows_on_a_visible_panel_at_once",
        a_changed_setting_shows_on_a_visible_panel_at_once,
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
    (
        "turnlilt_moves_no_held_panel_and_saves_no_move_of_its_own",
        turnlilt_moves_no_held_panel_and_saves_no_move_of_its_own,
    ),
    (
        "a_panel_that_leaves_keeps_its_last_words",
        a_panel_that_leaves_keeps_its_last_words,
    ),
    ("the_shortcut_only_ever_hides", the_shortcut_only_ever_hides),
    (
        "a_new_keyboard_layout_is_heard_in_the_background",
        a_new_keyboard_layout_is_heard_in_the_background,
    ),
    (
        "the_menu_says_why_the_captions_are_hidden",
        the_menu_says_why_the_captions_are_hidden,
    ),
    (
        "reading_the_closed_menu_does_nothing",
        reading_the_closed_menu_does_nothing,
    ),
    (
        "closing_the_menu_dismisses_what_it_said_when_it_opened",
        closing_the_menu_dismisses_what_it_said_when_it_opened,
    ),
    (
        "nothing_changes_in_an_open_menu",
        nothing_changes_in_an_open_menu,
    ),
    (
        "the_problem_of_the_meeting_hides_the_one_of_the_app",
        the_problem_of_the_meeting_hides_the_one_of_the_app,
    ),
    (
        "a_new_warning_closes_the_menu_before_anyone_starts",
        a_new_warning_closes_the_menu_before_anyone_starts,
    ),
    (
        "find_answer_shows_at_the_pointer_and_moves_nothing_above_it",
        find_answer_shows_at_the_pointer_and_moves_nothing_above_it,
    ),
    (
        "find_answer_covers_what_has_no_room",
        find_answer_covers_what_has_no_room,
    ),
    (
        "the_project_beside_find_answer_opens_a_menu",
        the_project_beside_find_answer_opens_a_menu,
    ),
    (
        "the_menu_changes_the_project_and_names_none_while_shared",
        the_menu_changes_the_project_and_names_none_while_shared,
    ),
    (
        "find_answer_works_while_the_user_reads_back",
        find_answer_works_while_the_user_reads_back,
    ),
    (
        "find_answer_takes_no_click_while_it_is_unseen",
        find_answer_takes_no_click_while_it_is_unseen,
    ),
    (
        "a_click_asks_only_about_the_sentence_it_began_on",
        a_click_asks_only_about_the_sentence_it_began_on,
    ),
    (
        "without_a_project_the_history_ignores_the_pointer",
        without_a_project_the_history_ignores_the_pointer,
    ),
    (
        "the_history_gets_no_higher_when_the_pointer_leaves",
        the_history_gets_no_higher_when_the_pointer_leaves,
    ),
    (
        "the_buttons_of_the_card_never_scroll_away",
        the_buttons_of_the_card_never_scroll_away,
    ),
    (
        "an_answer_says_what_was_found_and_where",
        an_answer_says_what_was_found_and_where,
    ),
    (
        "an_end_without_an_answer_says_what_is_known",
        an_end_without_an_answer_says_what_is_known,
    ),
    (
        "a_card_leaves_room_for_the_newest_caption",
        a_card_leaves_room_for_the_newest_caption,
    ),
    (
        "the_card_keeps_the_focus_and_hides_for_sharing",
        the_card_keeps_the_focus_and_hides_for_sharing,
    ),
    (
        "quit_takes_open_windows_off_the_screen",
        quit_takes_open_windows_off_the_screen,
    ),
];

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
const ALL_BUTTONS: [&str; 3] = ["Earlier Sentences", HIDE_AND_STOP[0], HIDE_AND_STOP[1]];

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
    let (row, english_row, start) = (29.0, 22.0, 50.0 + 8.0);
    let hello = || ("Hello.", whole("Xin chào."));
    for (content, texts, height) in [
        (Content::default(), vec![LISTENING], 50.0),
        (said(&[], "Hello."), vec!["Hello."], start + english_row),
        (loading(), vec![PREPARES, "Hello."], start + row),
        (said(&[hello()], ""), vec!["Xin chào."], start + row),
        (
            said(&[hello(), ("Yes.", whole("Vâng."))], "And now"),
            vec!["Xin chào.", "Vâng.", "And now"],
            start + row + 10.0 + row + 10.0 + english_row,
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
    assert_eq!(dismiss.alphaValue(), 1.0, "always there");
    // SAFETY: a button takes a press.
    assert!(unsafe { msg_send![&*dismiss, accessibilityPerformPress] });
    assert!(matches!(
        commands.borrow().last(),
        Some(Command::Dismiss(_))
    ));
    panel.show(message("Saving…", Icon::Busy, Controls::Saving));
    let children = self::children(&view);
    assert_eq!(names(&children, "AXButton"), ["Hide Captions"]);
    panel.show(Content {
        captions: sample_line(0).captions,
        ..message("Lost.", Icon::Warning, Controls::Meeting)
    });
    let children = self::children(&view);
    let texts = ["Lost.", LINES[0].1];
    assert_eq!(names(&children, "AXStaticText"), texts);
    assert_eq!(names(&children, "AXButton"), ALL_BUTTONS);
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
        const PNG: usize = 4;
        // SAFETY: plain methods of NSView, NSAppearance and NSBitmapImageRep with their documented
        // types.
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
                msg_send![&image, representationUsingType: PNG, properties: &*none];
            let written: bool = msg_send![&data.unwrap(), writeToFile: &*file, atomically: true];
            assert!(written);
            let () = msg_send![&view, setAppearance: None::<&AnyObject>];
        }
    }
}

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
        for field in &drawn[..2] {
            let stage = stage_of(field);
            let frame = field.frame();
            assert!(frame.origin.y >= 0.0, "{size:?}");
            assert!(frame.origin.y + frame.size.height <= stage.bounds().size.height);
        }
        let (being_said, clip) = (&drawn[2], stage_of(&drawn[2]));
        let (inner, outer) = (being_said.frame(), clip.bounds().size.height);
        assert!(inner.origin.y < 0.0 && inner.size.height > outer);
        assert_eq!(inner.origin.y + inner.size.height, outer, "its end shows");
        picture(&panel, &format!("long-{size:?}"));
    }
    panel.show(sample_line(0));
    assert_eq!(panel.height(), 116.0, "a journey waits for this height");
    let part = |index: usize| (LINES[index].0, Vietnamese::Partial("Nếu".into()));
    let done = |index: usize| (LINES[index].0, whole(LINES[index].1));
    for lines in [
        vec![part(1)],
        vec![done(1), part(2)],
        vec![done(1), done(2)],
    ] {
        panel.show(said(&lines, ""));
    }
    assert_eq!(panel.height(), 300.0, "a journey waits for this height");
}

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

    panel.show(sample_line(0));
    panel.show(said(&[(english, Vietnamese::Awaited)], ""));
    let shorter_than_its_english = whole("Ngắn.");
    panel.show(said(&[(english, shorter_than_its_english)], ""));
    assert_eq!(panel.height(), height);

    let endless = "This never ends and ".repeat(60);
    panel.show(said(&[(&endless, whole(&endless))], "Newest words."));
    assert_eq!(panel.height(), 50.0 + 8.0 + 14.0 * 29.0);
    let fields = text_fields(&panel);
    let stage = stage_of(&fields[0]);
    let clip = stage_of(&fields[1]).frame();
    assert_eq!(clip.origin.y + clip.size.height, stage.bounds().size.height);
}

fn a_translation_is_written_in_its_place_word_by_word() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, _) = panel(profile.path());
    let (mut captions, now) = (Captions::default(), Instant::now());
    captions.set_vietnamese(true);
    let mut segments = Vec::new();
    let mut say = |captions: &mut Captions, id: u64, text: &str, is_final| {
        let after_a_long_pause = id.cast_signed() * 5_000_000_000;
        segments.retain(|it: &Segment| it.id != SegmentId(id));
        segments.push(Segment {
            id: SegmentId(id),
            source: Source::SystemAudio,
            revision: 1 + u32::from(is_final),
            start_frame: id,
            end_frame: id + 1,
            start_ns: after_a_long_pause,
            end_ns: after_a_long_pause,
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
    let one_clause = |index: usize| LINES[index].0.replace(',', "");
    let text = LINES[1].1.into();
    let line = say(&mut captions, 1, &one_clause(1), true).unwrap();
    captions.hear(TranslationEvent::Translated { line, text }, now);
    let (english, vietnamese) = (one_clause(2), LINES[2].1);
    say(&mut captions, 2, &english[..60], false);
    show(&mut captions);
    picture(&panel, "order-1-said");
    let line = say(&mut captions, 2, &english, true).unwrap();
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

fn voiceover_keeps_its_place_while_the_words_change() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, _) = panel(profile.path());
    let view = panel.window().contentView().unwrap();
    let texts = || {
        let mut all = children(&view);
        all.retain(|child| text(child, "role") == "AXStaticText");
        all
    };
    let earlier = || (LINES[0].0, whole(LINES[0].1));
    let part = Vietnamese::Partial("Khoản".into());
    panel.show(said(&[earlier(), (LINES[1].0, part)], "And"));
    let before = texts();
    assert_eq!(before.len(), 3);
    let done = (LINES[1].0, whole(LINES[1].1));
    panel.show(said(&[earlier(), done], "And now"));
    let after = texts();
    assert_eq!(text(&after[1], "value"), LINES[1].1);
    let same = |(a, b): (&Retained<AnyObject>, &Retained<AnyObject>)| ptr::eq(&**a, &**b);
    assert!(before.iter().zip(&after).all(same), "the same elements");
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
    let shown = on_screen(&panel);
    assert!(
        shown
            .windows(2)
            .any(|it| it[0].0 == LINES[1].1 && it[1].0 == LINES[1].0)
    );
    picture(&panel, "history");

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

    let to_the_start = 100_000;
    wheel(&panel, to_the_start, false);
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
    wheel(&panel, 500, false);
    let to_the_end = -100_000;
    wheel(&panel, to_the_end, false);
    assert!(button(&panel, "Back to now").is_none());

    later.style.vietnamese = false;
    later.captions.translates = false;
    panel.show(later.clone());
    wheel(&panel, 60, false);
    let shown = on_screen(&panel);
    let is_english = |it: &(String, f64)| LINES.iter().any(|line| line.0 == it.0);
    assert!(shown.iter().all(is_english));
    picture(&panel, "history-english");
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

fn joined_to_the_one_before(content: &Content, index: usize) -> Content {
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
    let above_on_and_across_the_upper_edge =
        (1..8).flat_map(|end| [60, 130, 200].map(|up| (end, up)));
    for (end, up) in above_on_and_across_the_upper_edge {
        let meeting = talk(9);
        panel.show(meeting.clone());
        wheel(&panel, up, false);
        let height = panel.height();
        let before = on_screen(&panel);
        panel.show(joined_to_the_one_before(&meeting, end));
        let after = on_screen(&panel);
        assert_eq!(after.last(), before.last(), "{end} {up}");
        assert_eq!(panel.height(), height);
        assert!(button(&panel, "Back to now").is_some());
        press(&panel, "Back to now");
    }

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
    let places_of_captions = || -> Vec<(String, f64)> {
        let mut fields = text_fields(&panel);
        let view = panel.window().contentView().unwrap();
        let is_the_message = |it: &NSTextField| stage_of(it) == view;
        fields.retain(|it| !is_the_message(it));
        let place = |it: &Retained<NSTextField>| {
            let y = it.frame().origin.y + stage_of(it).frame().origin.y;
            (it.stringValue().to_string(), y)
        };
        fields.iter().map(place).collect()
    };
    panel.show(talk(9));
    wheel(&panel, 60, false);
    let (before, height) = (places_of_captions(), panel.height());
    let long = "Vietnamese isn’t available. Captions go on in English. ".repeat(2);
    for words in ["Lost.", NO_VIETNAMESE, &long] {
        panel.show(Content {
            captions: talk(9).captions,
            ..message(words, Icon::Warning, Controls::Meeting)
        });
        let shown = places_of_captions();
        assert!(
            shown.len() > 2 && shown.iter().all(|it| before.contains(it)),
            "{words}"
        );
        assert_eq!(panel.height(), height);
        picture(&panel, "history-message");
        panel.show(talk(9));
        assert_eq!(
            (places_of_captions(), panel.height()),
            (before.clone(), height),
            "{words}"
        );
    }

    let short = || sized(TextSize::S, sample_line(0));
    panel.show(message("Saved", Icon::Done, Controls::Outcome));
    panel.show(short());
    wheel(&panel, 60, false);
    let (before, height) = (places_of_captions(), panel.height());
    let higher_than_the_history = long.repeat(3);
    panel.show(Content {
        captions: short().captions,
        style: short().style,
        ..message(&higher_than_the_history, Icon::Warning, Controls::Meeting)
    });
    assert!(panel.height() > height);
    panel.show(short());
    assert_eq!((places_of_captions(), panel.height()), (before, height));
}

fn the_history_works_without_a_pointer_and_ends_when_the_panel_hides() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, commands) = panel(profile.path());
    let window = panel.window();
    keep_unseen(window);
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
        window.setAnimationBehavior(NSWindowAnimationBehavior::UtilityWindow);
        panel.render(hidden, talk(30), 1);
        assert!(is_back());
        if hidden == Presentation::HiddenForSharing {
            let fade = window.animationBehavior();
            assert_eq!(fade, NSWindowAnimationBehavior::None);
        }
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

fn wheel(panel: &LivePanel, points: i32, goes_on_by_itself: bool) {
    const IN_POINTS: u32 = 0;
    const MOMENTUM_PHASE: u32 = 123;
    const GOES_ON: i64 = 2;
    let view = panel.window().contentView().unwrap();
    view.layoutSubtreeIfNeeded();
    let under_the_pointer = view.hitTest(NSPoint::new(120.0, 70.0)).unwrap_or(view);
    // SAFETY: an event with one wheel, sent and released here.
    unsafe {
        let event = CGEventCreateScrollWheelEvent2(ptr::null(), IN_POINTS, 1, points, 0, 0);
        assert!(!event.is_null());
        if goes_on_by_itself {
            CGEventSetIntegerValueField(event, MOMENTUM_PHASE, GOES_ON);
        }
        let shown: Option<Retained<NSEvent>> = msg_send![NSEvent::class(), eventWithCGEvent: event];
        under_the_pointer.scrollWheel(&shown.unwrap());
        CFRelease(event);
    }
}

const PROJECT: &str = "Parcel tracker";

fn answering(content: Content, view: AnswerView) -> Content {
    let answer = AnswerCard {
        is_possible: true,
        view,
        ..AnswerCard::default()
    };
    Content { answer, ..content }
}

fn caption_id(id: u64) -> CaptionId {
    CaptionId {
        segment: SegmentId(id),
        sentence: 0,
    }
}

fn point_at(panel: &LivePanel, y: Option<f64>) {
    const MOVED: usize = 5;
    let view = panel.window().contentView().unwrap();
    let in_window = view.convertPoint_toView(NSPoint::new(60.0, y.unwrap_or(-50.0)), None);
    // SAFETY: an event without a window, and handlers that only read its place.
    unsafe {
        let event: Option<Retained<NSEvent>> = msg_send![
            NSEvent::class(),
            mouseEventWithType: MOVED,
            location: in_window,
            modifierFlags: 0_usize,
            timestamp: 0.0_f64,
            windowNumber: 0_isize,
            context: None::<&AnyObject>,
            eventNumber: 0_isize,
            clickCount: 0_isize,
            pressure: 0.0_f32,
        ];
        let event = event.unwrap();
        if y.is_some() {
            let () = msg_send![&*view, mouseEntered: &*event];
            let () = msg_send![&*view, mouseMoved: &*event];
        } else {
            let () = msg_send![&*view, mouseExited: &*event];
        }
    }
}

fn captions_of(panel: &LivePanel) -> Vec<(String, f64)> {
    let view = panel.window().contentView().unwrap();
    let fields = text_fields(panel).into_iter();
    let fields = fields.filter(|it| card(panel).is_none_or(|card| !it.isDescendantOf(&card)));
    let place = |it: Retained<NSTextField>| {
        let y = it.convertRect_toView(it.bounds(), Some(&view)).origin.y;
        (it.stringValue().to_string(), y)
    };
    fields.map(place).collect()
}

fn card(panel: &LivePanel) -> Option<Retained<NSView>> {
    let all = children(&panel.window().contentView().unwrap()).into_iter();
    let mut groups = all.filter(|it| text(it, "role") == "AXGroup");
    groups.next().map(|it| it.downcast().unwrap())
}

fn card_says(panel: &LivePanel) -> Vec<String> {
    names(&children(&card(panel).unwrap()), "AXStaticText")
}

fn card_offers(panel: &LivePanel) -> Vec<String> {
    names(&children(&card(panel).unwrap()), "AXButton")
}

fn card_button(panel: &LivePanel, name: &str) -> Retained<NSView> {
    let mut all = children(&card(panel).unwrap()).into_iter();
    let found = all.find(|it| text(it, "label") == name);
    found
        .unwrap_or_else(|| panic!("no button {name}"))
        .downcast()
        .unwrap()
}

fn press_in_card(panel: &LivePanel, name: &str) {
    // SAFETY: a button takes a press.
    assert!(unsafe { msg_send![&*card_button(panel, name), accessibilityPerformPress] });
}

fn pictures_in_every_size(panel: &LivePanel, name: &str, content: &Content) {
    for size in SIZES {
        panel.show(sized(size, content.clone()));
        picture(panel, &format!("{name}-{size:?}"));
    }
    panel.show(content.clone());
}

fn asked_for(commands: &Reported) -> Option<CaptionId> {
    let mut asked = commands.take().into_iter().filter_map(|it| match it {
        Command::FindAnswer(sentence) => Some(sentence),
        _ => None,
    });
    asked.next_back()
}

fn find_answer_shows_at_the_pointer_and_moves_nothing_above_it() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, commands) = panel(profile.path());
    let two = || {
        let lines = [0, 1].map(|index: usize| (LINES[index].0, whole(LINES[index].1)));
        said(&lines, "So the next step")
    };
    let asked = || answering(two(), AnswerView::Closed);
    panel.show(two());
    let (plain, height) = (captions_of(&panel), panel.height());
    point_at(&panel, Some(plain[1].1 + 5.0));
    assert!(button(&panel, "Find Answer").is_none(), "no project");
    assert_eq!(
        (captions_of(&panel), panel.height()),
        (plain.clone(), height)
    );
    point_at(&panel, None);

    panel.show(asked());
    assert_eq!(
        (captions_of(&panel), panel.height()),
        (plain.clone(), height)
    );
    let find = || button(&panel, "Find Answer").unwrap();
    assert_eq!(find().alphaValue(), 0.0, "only for assistive technology");
    press(&panel, "Find Answer");
    assert_eq!(asked_for(&commands), Some(caption_id(2)));

    point_at(&panel, Some(plain[2].1 + 5.0));
    assert_eq!(find().alphaValue(), 0.0, "this one is not finished");
    point_at(&panel, Some(plain[1].1 + 5.0));
    let second = captions_of(&panel);
    assert_eq!(second[..2], plain[..2], "nothing above the pointer moves");
    assert_eq!(find().alphaValue(), 1.0);
    assert!(
        find().frame().origin.y > plain[1].1 + 29.0,
        "below its sentence"
    );
    picture(&panel, "find-answer");
    commands.take();
    press(&panel, "Find Answer");
    assert_eq!(asked_for(&commands), Some(caption_id(2)));

    point_at(&panel, Some(plain[0].1 + 5.0));
    let first = captions_of(&panel);
    assert_eq!(first[0], plain[0]);
    point_at(&panel, Some(first[1].1 + 5.0));
    assert_eq!(
        captions_of(&panel),
        first,
        "the way down moves nothing either"
    );
    commands.take();
    press(&panel, "Find Answer");
    assert_eq!(asked_for(&commands), Some(caption_id(2)));

    let mut next = asked();
    let more = said(
        &[
            ("a", whole("a")),
            ("b", whole("b")),
            ("New.", whole("Mới.")),
        ],
        "",
    );
    next.captions
        .sentences
        .push(more.captions.sentences[2].clone());
    next.captions.live = 1..3;
    panel.show(next);
    press(&panel, "Find Answer");
    assert_eq!(
        asked_for(&commands),
        Some(caption_id(2)),
        "the button stays with the sentence that the user chose"
    );

    panel.show(asked());
    point_at(&panel, None);
    assert_eq!((captions_of(&panel), panel.height()), (plain, height));
    assert_eq!(find().alphaValue(), 0.0);
}

fn find_answer_covers_what_has_no_room() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, _) = panel(profile.path());
    let endless = "This never ends and ".repeat(60);
    let content = said(&[("Yes.", whole("Vâng.")), (&endless, whole(&endless))], "");
    panel.show(answering(content, AnswerView::Closed));
    let (before, height) = (captions_of(&panel), panel.height());
    point_at(&panel, Some(height - 40.0));
    assert_eq!((captions_of(&panel), panel.height()), (before, height));
    let find = button(&panel, "Find Answer").unwrap();
    let frame = find.frame();
    assert_eq!(find.alphaValue(), 1.0);
    assert!(frame.origin.y > 58.0 && frame.origin.y + frame.size.height < height);
    picture(&panel, "find-answer-covers");
}

const WEBSITE: ProjectId = ProjectId([2; 16]);

fn projects(name: &str) -> ProjectChoice {
    let chosen = ProjectId([1; 16]);
    ProjectChoice {
        projects: vec![(chosen, name.into()), (WEBSITE, "Website".into())],
        chosen: Some(chosen),
    }
}

type WhileOpen = Box<dyn Fn(&NSMenu)>;

thread_local! {
    static WHILE_OPEN: RefCell<Option<WhileOpen>> = const { RefCell::new(None) };
    static ENDED_AT_ONCE: Cell<usize> = const { Cell::new(0) };
}

// Forced by AppKit: a real menu would wait for a click on the screen of whoever runs the tests.
fn answer_menus_with(answer: impl Fn(&NSMenu) + 'static) {
    type Open = extern "C-unwind" fn(&NSMenu, Sel, *mut NSMenuItem, NSPoint, *mut NSView) -> Bool;
    type End = extern "C-unwind" fn(&NSMenu, Sel);
    extern "C-unwind" fn open(
        menu: &NSMenu,
        _: Sel,
        _: *mut NSMenuItem,
        _: NSPoint,
        _: *mut NSView,
    ) -> Bool {
        WHILE_OPEN.with_borrow(|answer| answer.as_ref().expect("an answer")(menu));
        Bool::YES
    }
    extern "C-unwind" fn end(_: &NSMenu, _: Sel) {
        ENDED_AT_ONCE.set(ENDED_AT_ONCE.get() + 1);
    }
    WHILE_OPEN.set(Some(Box::new(answer)));
    let replace = |selector: Sel, with: Imp| {
        let method = NSMenu::class()
            .instance_method(selector)
            .expect("of NSMenu");
        // SAFETY: both functions have the signature of the method that they replace.
        unsafe { method.set_implementation(with) };
    };
    // SAFETY: the runtime keeps every implementation under this type.
    unsafe {
        replace(
            sel!(popUpMenuPositioningItem:atLocation:inView:),
            std::mem::transmute::<Open, Imp>(open),
        );
        replace(
            sel!(cancelTrackingWithoutAnimation),
            std::mem::transmute::<End, Imp>(end),
        );
    }
}

fn offered(menu: &NSMenu) -> Vec<(String, bool)> {
    let items = menu.itemArray();
    let items = items.iter().filter(|it| !it.isSeparatorItem());
    items
        .map(|it| (it.title().to_string(), it.state() == NSControlStateValueOn))
        .collect()
}

fn choose(menu: &NSMenu, title: &str) {
    menu.performActionForItemAtIndex(menu.indexOfItemWithTitle(&NSString::from_str(title)));
}

fn the_project_beside_find_answer_opens_a_menu() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, commands) = panel(profile.path());
    let panel = Rc::new(panel);
    keep_unseen(panel.window());
    let lines = [0, 1].map(|index: usize| (LINES[index].0, whole(LINES[index].1)));
    let asked = || answering(said(&lines, ""), AnswerView::Closed);
    let with = |name: &str| Content {
        projects: Arc::new(projects(name)),
        ..asked()
    };
    panel.show(asked());
    assert!(button(&panel, "Project").is_none(), "none is chosen");
    panel.show(Content {
        projects: Arc::new(projects(PROJECT)),
        ..said(&lines, "")
    });
    assert!(button(&panel, "Project").is_none(), "nothing can be asked");

    panel.render(Presentation::Visible, with(PROJECT), 1);
    let project = || button(&panel, "Project, ").unwrap();
    assert_eq!(project().alphaValue(), 0.0, "only for assistive technology");
    let line = captions_of(&panel)[1].1;
    point_at(&panel, Some(line + 5.0));
    let find = button(&panel, "Find Answer").unwrap();
    let (left, right) = (find.frame(), project().frame());
    assert_eq!(project().alphaValue(), 1.0);
    assert!(right.origin.x >= left.origin.x + left.size.width - 12.0);
    assert!(is_hit_in_its_middle(&panel, &project()));
    picture(&panel, "find-answer-project");

    let seen: Rc<RefCell<Vec<(String, bool)>>> = Rc::default();
    let keeps = Rc::new(Cell::new(false));
    answer_menus_with({
        let (seen, keeps) = (Rc::clone(&seen), Rc::clone(&keeps));
        let panel = Rc::downgrade(&panel);
        move |menu| {
            let panel = panel.upgrade().unwrap();
            point_at(&panel, None);
            let project = button(&panel, "Project, ").unwrap();
            keeps.set(panel.has_attention() && project.alphaValue() == 1.0);
            seen.replace(offered(menu));
            choose(menu, "Website");
        }
    });
    commands.take();
    press(&panel, "Project, ");
    let expected = [("No Project", false), (PROJECT, true), ("Website", false)];
    assert_eq!(*seen.borrow(), expected.map(|it| (it.0.to_owned(), it.1)));
    assert!(keeps.get(), "nothing moves below an open menu");
    let chosen = Command::ChooseProject(Some(WEBSITE));
    assert!(commands.take().contains(&chosen));

    let long = "The shipping platform with its warehouse and its returns desk";
    panel.show(with(long));
    let room = panel.window().contentView().unwrap().bounds().size.width;
    for (name, content) in [
        ("find-answer-long-project", with(long)),
        ("find-answer-covers-project", {
            let endless = "This never ends and ".repeat(60);
            let lines = [("Yes.", whole("Vâng.")), (&*endless, whole(&endless))];
            Content {
                projects: Arc::new(projects(long)),
                ..answering(said(&lines, ""), AnswerView::Closed)
            }
        }),
    ] {
        point_at(&panel, None);
        panel.show(content);
        let line = captions_of(&panel)[1].1;
        point_at(&panel, Some(line + 5.0));
        let button = project();
        let frame = button.frame();
        assert!(frame.size.width > 60.0 && frame.origin.x + frame.size.width <= room);
        assert_eq!(text(&button, "label"), format!("Project, {long}"));
        assert_eq!(button.toolTip().unwrap().to_string(), long);
        picture(&panel, name);
    }

    let hides = Rc::downgrade(&panel);
    answer_menus_with(move |_| {
        let panel = hides.upgrade().unwrap();
        panel.render(Presentation::HiddenForSharing, Content::default(), 1);
    });
    let before = ENDED_AT_ONCE.get();
    press(&panel, "Project, ");
    assert_eq!(ENDED_AT_ONCE.get(), before + 1, "the menu names projects");
    assert!(!panel.has_attention());
}

fn the_menu_changes_the_project_and_names_none_while_shared() {
    let (item, commands) = status_item();
    let choice = projects(PROJECT);
    let show = |meeting: &Menu, presentation, is_shared| {
        item.render(&MenuState {
            meeting,
            revision: 1,
            glyph: &Glyph::default(),
            next: None,
            projects: &choice,
            has_note: false,
            earlier: &Default::default(),
            presentation,
            is_shared,
            shortcut: None,
            fix_path: None,
            problem: None,
            is_open: true,
        });
    };
    let rows = || menu_rows(&item).into_iter().map(|it| it.0);
    show(&idle(None), Presentation::NoMeeting, false);
    let named = format!("Project: {PROJECT}");
    let first: Vec<_> = rows().take(2).collect();
    assert_eq!(first, ["Start Meeting", &named]);
    let projects = {
        let items = item.menu().itemArray();
        let row = items.iter().find(|it| it.title().to_string() == named);
        row.unwrap().submenu().unwrap()
    };
    choose(&projects, "Website");
    choose(&projects, "No Project");
    let chosen = [Some(WEBSITE), None].map(Command::ChooseProject);
    assert_eq!(commands.take(), chosen);

    for presentation in [
        Presentation::HiddenForSharing,
        Presentation::HiddenByUser,
        Presentation::Visible,
    ] {
        show(&recording(), presentation, false);
        assert!(rows().any(|it| it == named), "a meeting can change it too");
        show(&recording(), presentation, true);
        assert!(rows().all(|it| !it.contains(PROJECT)), "{presentation:?}");
        assert!(rows().any(|it| it == "Project"));
    }
    show(&recording(), Presentation::Visible, false);
    open_menu(&item);
    show(&recording(), Presentation::HiddenForSharing, true);
    assert!(rows().all(|it| !it.contains(PROJECT)), "also an open menu");
    close_menu(&item);
    show(&Menu::default(), Presentation::NoMeeting, false);
    assert!(
        rows().all(|it| !it.contains("Project")),
        "nothing to choose for"
    );
}

fn find_answer_works_while_the_user_reads_back() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, commands) = panel(profile.path());
    panel.show(answering(talk(9), AnswerView::Closed));
    wheel(&panel, 300, false);
    let (before, height) = (captions_of(&panel), panel.height());
    let (text, y) = before
        .iter()
        .find(|it| it.1 > 60.0 && it.0 == LINES[1].1)
        .unwrap();
    point_at(&panel, Some(y + 5.0));
    let after = captions_of(&panel);
    assert_eq!(panel.height(), height);
    for line in before.iter().filter(|it| it.1 <= *y) {
        assert!(after.contains(line), "{text} or something above it moved");
    }
    commands.take();
    press(&panel, "Find Answer");
    let id = asked_for(&commands).expect("a question");
    assert_eq!(id.segment.0 % 3, 2, "one of those with the second line");
    picture(&panel, "history-find-answer");
    point_at(&panel, None);
    assert_eq!((captions_of(&panel), panel.height()), (before, height));

    panel.show(answering(talk(9), found(Certainty::FoundInCode, &PROOFS)));
    let button_back = 34.0;
    let most = 50.0 + 8.0 + 14.0 * 29.0 + button_back;
    assert!(panel.height() <= most, "{}", panel.height());
    assert!(button(&panel, "Back to now").is_some());
    picture(&panel, "history-answer");
}

fn live_part(all: &Content, sentences: std::ops::Range<usize>) -> Content {
    let mut part = all.clone();
    part.captions.sentences.truncate(sentences.end);
    part.captions.live = sentences;
    answering(part, AnswerView::Closed)
}

fn is_hit_in_its_middle(panel: &LivePanel, target: &NSView) -> bool {
    let view = panel.window().contentView().unwrap();
    view.setFrameSize(NSSize::new(panel.width(), panel.height()));
    let NSRect { origin, size } = target.bounds();
    let middle = NSPoint::new(origin.x + size.width / 2.0, origin.y + size.height / 2.0);
    let middle = target.convertPoint_toView(middle, Some(&stage_of_view(&view)));
    let hit = view.hitTest(middle);
    hit.is_some_and(|it| ptr::eq(&*it, target))
}

fn find_answer_takes_no_click_while_it_is_unseen() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, commands) = panel(profile.path());
    let all = talk(4);
    panel.show(live_part(&all, 0..2));
    let find = button(&panel, "Find Answer").unwrap();
    assert!(!is_hit_in_its_middle(&panel, &find), "nobody points at it");
    let first = captions_of(&panel)[0].1;
    point_at(&panel, Some(first + 5.0));
    assert!(is_hit_in_its_middle(&panel, &find));

    panel.show(live_part(&all, 2..4));
    assert_eq!(find.alphaValue(), 0.0, "its sentence left");
    assert!(!is_hit_in_its_middle(&panel, &find));
    commands.take();
    press(&panel, "Find Answer");
    assert_eq!(asked_for(&commands), Some(caption_id(4)), "VoiceOver can");
}

fn mouse_event(panel: &LivePanel, kind: usize, at: NSPoint) -> Retained<NSEvent> {
    // SAFETY: a plain mouse event in the window of the panel.
    let event: Option<Retained<NSEvent>> = unsafe {
        msg_send![
            NSEvent::class(),
            mouseEventWithType: kind,
            location: at,
            modifierFlags: 0_usize,
            timestamp: 0.0_f64,
            windowNumber: panel.window().windowNumber(),
            context: None::<&AnyObject>,
            eventNumber: 0_isize,
            clickCount: 1_isize,
            pressure: 1.0_f32,
        ]
    };
    event.unwrap()
}

fn a_click_asks_only_about_the_sentence_it_began_on() {
    const DOWN: usize = 1;
    const UP: usize = 2;
    let profile = tempfile::tempdir().unwrap();
    let (panel, commands) = panel(profile.path());
    let panel = Rc::new(panel);
    keep_unseen(panel.window());
    let all = talk(4);
    for (next, asked) in [(0..2, Some(caption_id(1))), (2..4, None)] {
        panel.render(Presentation::Visible, live_part(&all, 0..2), 1);
        let first = captions_of(&panel)[0].1;
        point_at(&panel, None);
        point_at(&panel, Some(first + 5.0));
        let find = button(&panel, "Find Answer").unwrap();
        assert!(is_hit_in_its_middle(&panel, &find));
        let size = find.bounds().size;
        let middle = NSPoint::new(size.width / 2.0, size.height / 2.0);
        let middle = find.convertPoint_toView(middle, None);
        commands.take();
        let (held, content) = (Rc::clone(&panel), live_part(&all, next.clone()));
        let change = block2::RcBlock::new(move |_: std::ptr::NonNull<NSTimer>| {
            held.render(Presentation::Visible, content.clone(), 1);
            let find = button(&held, "Find Answer").unwrap();
            let size = find.bounds().size;
            let middle = NSPoint::new(size.width / 2.0, size.height / 2.0);
            let at = find.convertPoint_toView(middle, None);
            let main = MainThreadMarker::new().unwrap();
            let app = NSApplication::sharedApplication(main);
            app.postEvent_atStart(&mouse_event(&held, UP, at), false);
        });
        // SAFETY: the timer fires on this thread, in the loop that follows the mouse.
        unsafe {
            let timer = NSTimer::timerWithTimeInterval_repeats_block(0.05, false, &change);
            NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
        }
        find.mouseDown(&mouse_event(&panel, DOWN, middle));
        assert_eq!(asked_for(&commands), asked, "{next:?}");
    }
}

fn heights_when_the_pointer_leaves(content: fn(Content) -> Content) -> [f64; 2] {
    let profile = tempfile::tempdir().unwrap();
    let (panel, _) = panel(profile.path());
    let all = talk(5);
    let part = |count| content(live_part(&all, count - 2..count));
    panel.show(part(2));
    wheel(&panel, 300, false);
    let first = captions_of(&panel)[0].1;
    point_at(&panel, Some(first + 5.0));
    panel.show(part(5));
    let (before, captions) = (panel.height(), captions_of(&panel));
    point_at(&panel, None);
    assert_eq!(captions_of(&panel)[0], captions[0], "nothing jumps");
    [before, panel.height()]
}

fn without_a_project_the_history_ignores_the_pointer() {
    let [before, after] = heights_when_the_pointer_leaves(|it| Content {
        answer: AnswerCard::default(),
        ..it
    });
    assert_eq!(after, before);
}

fn the_history_gets_no_higher_when_the_pointer_leaves() {
    let [before, after] = heights_when_the_pointer_leaves(|it| it);
    assert_eq!(after, before);
}

fn the_buttons_of_the_card_never_scroll_away() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, _) = panel(profile.path());
    let endless = "This never ends and ".repeat(40);
    let mut long = found(Certainty::FoundInCode, &PROOFS);
    if let AnswerView::Ready { wording, facts, .. } = &mut long {
        wording.english = endless.as_str().into();
        Arc::make_mut(facts).meant = endless.as_str().into();
    }
    let failed = AnswerView::Failed {
        sentence: QUESTION.into(),
        problem: AnswerProblem::SignedOut,
        delivery: Delivery::NotSent,
    };
    let views = [
        (long, &["Copy Answer", "Close"][..]),
        (failed, &["Close"]),
        (looks(), &["Stop Looking"]),
    ];
    for (view, buttons) in views {
        for size in SIZES {
            for captions in [asks(), talk(2)] {
                panel.show(sized(size, answering(captions, view.clone())));
                let card = card(&panel).unwrap();
                card.layoutSubtreeIfNeeded();
                let bounds = card.bounds().size;
                for name in buttons {
                    let button = card_button(&panel, name);
                    let NSRect { origin, size: own } =
                        button.convertRect_toView(button.bounds(), Some(&card));
                    assert!(
                        origin.y >= 0.0 && origin.y + own.height <= bounds.height,
                        "{name} in {size:?}: {origin:?} {own:?} of {bounds:?}"
                    );
                    let scrolls = button.enclosingScrollView().is_some();
                    assert!(!scrolls || *name == "Stop Looking", "{name} scrolls");
                    assert!(is_hit_in_its_middle(&panel, &button), "{name} in {size:?}");
                }
            }
        }
    }
}

const QUESTION: &str = "If a notification fails, how many times do we try again?";

fn asks() -> Content {
    let line = whole("Nếu gửi thông báo bị lỗi thì mình thử lại mấy lần?");
    said(&[(QUESTION, line)], "")
}

fn looks() -> AnswerView {
    AnswerView::Looking {
        sentence: QUESTION.into(),
        project: PROJECT.into(),
        since: Instant::now(),
    }
}

const SAY: &str = "We try twice more, so three times in total. That’s only for timeouts. Any other error isn’t retried.";
const MEANS: &str = "Mình thử thêm hai lần, tổng cộng ba lần. Chỉ áp dụng khi bị timeout. Lỗi khác thì không thử lại.";

fn found(certainty: Certainty, proofs: &[(&str, u32, &str)]) -> AnswerView {
    let proofs = proofs.iter().map(|&(file, line, quote)| Proof {
        file: file.into(),
        line,
        quote: quote.into(),
    });
    AnswerView::Ready {
        sentence: QUESTION.into(),
        project: PROJECT.into(),
        facts: Arc::new(Facts {
            meant: "How many times do we try again?".into(),
            certainty,
            points: Vec::new(),
            proofs: proofs.collect(),
        }),
        wording: Wording {
            style: SpeakingStyle::Natural,
            english: SAY.into(),
            vietnamese: MEANS.into(),
        },
    }
}

const PROOFS: [(&str, u32, &str); 2] = [
    ("src/jobs/notify.ts", 5, "retry(send, 2)"),
    ("src/config.ts", 2, "retries: 2"),
];

fn an_answer_says_what_was_found_and_where() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, commands) = panel(profile.path());
    for (name, certainty, proofs, state) in [
        (
            "found",
            Certainty::FoundInCode,
            &PROOFS[..],
            "Found in the code",
        ),
        (
            "not-certain",
            Certainty::NotCertain,
            &PROOFS[1..],
            "Not certain. It may exist somewhere else.",
        ),
        (
            "not-found",
            Certainty::NotFound,
            &[],
            "Not found in Parcel tracker",
        ),
    ] {
        let content = answering(asks(), found(certainty, proofs));
        pictures_in_every_size(&panel, &format!("answer-{name}"), &content);
        let mut expected = vec!["How many times do we try again?", SAY, MEANS, state];
        expected.extend((proofs.len() > 1).then_some(" · "));
        assert_eq!(card_says(&panel), expected);
    }

    panel.show(answering(asks(), found(Certainty::FoundInCode, &PROOFS)));
    let offered = [
        "Close",
        "notify.ts, line 5",
        "config.ts, line 2",
        "Copy Answer",
    ];
    assert_eq!(card_offers(&panel), offered);
    let quote = card_button(&panel, "config.ts, line 2").toolTip();
    assert_eq!(quote.unwrap().to_string(), "retries: 2");
    for name in offered {
        // SAFETY: a plain getter of NSButton.
        let key: Retained<NSString> =
            unsafe { msg_send![&*card_button(&panel, name), keyEquivalent] };
        assert!(key.is_empty(), "no key presses {name}");
        press_in_card(&panel, name);
    }
    let pressed = [
        AnswerAction::Close,
        AnswerAction::Source(0),
        AnswerAction::Source(1),
        AnswerAction::Copy,
    ];
    assert_eq!(*commands.borrow(), pressed.map(Command::Answer));

    let mut failed = answering(asks(), found(Certainty::FoundInCode, &PROOFS));
    failed.answer.source_missing = true;
    panel.show(failed);
    let said = card_says(&panel);
    assert!(said.contains(&"This file isn’t in the project folder anymore.".to_owned()));
    assert!(said.contains(&SAY.to_owned()), "the answer stays");
    picture(&panel, "answer-source-missing");
}

fn an_end_without_an_answer_says_what_is_known() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, commands) = panel(profile.path());
    let sentence = || UserText::from(QUESTION);
    let mut looks = answering(asks(), looks());
    looks.answer.seconds = 8;
    pictures_in_every_size(&panel, "answer-looking", &looks);
    assert_eq!(card_says(&panel), ["Looking in Parcel tracker… 8 s"]);
    let label = children(&card(&panel).unwrap())[0].clone();
    looks.answer.seconds = 9;
    panel.show(looks);
    assert_eq!(text(&label, "value"), "Looking in Parcel tracker… 9 s");
    press_in_card(&panel, "Stop Looking");
    assert_eq!(commands.take(), [Command::Answer(AnswerAction::Stop)]);

    const NOT_SENT: &str = "This request wasn’t sent.";
    const MAY_BE_SENT: &str = "Stopped waiting. Your request may have been sent to Claude.";
    for (delivery, words) in [
        (Delivery::NotSent, NOT_SENT),
        (Delivery::MaySent, MAY_BE_SENT),
    ] {
        let sentence = sentence();
        panel.show(answering(
            asks(),
            AnswerView::Stopped { sentence, delivery },
        ));
        assert_eq!(card_says(&panel), [words]);
        picture(&panel, &format!("answer-stopped-{delivery:?}"));
    }
    for (problem, words) in [
        (
            AnswerProblem::NotInstalled,
            "Claude Code isn’t installed on this Mac.",
        ),
        (
            AnswerProblem::SignedOut,
            "Claude Code is signed out. Sign in there, then try again.",
        ),
        (
            AnswerProblem::ProjectUnreadable,
            "The folder of this project is gone, or Git doesn’t track it.",
        ),
        (
            AnswerProblem::TookTooLong,
            "Claude took too long to answer.",
        ),
        (
            AnswerProblem::NotWorking,
            "Claude Code couldn’t give an answer.",
        ),
    ] {
        let failed = AnswerView::Failed {
            sentence: sentence(),
            problem,
            delivery: Delivery::MaySent,
        };
        panel.show(answering(asks(), failed));
        assert_eq!(card_says(&panel), [words, MAY_BE_SENT]);
        assert_eq!(card_offers(&panel), ["Close"]);
        picture(&panel, &format!("answer-failed-{problem:?}"));
    }
    press_in_card(&panel, "Close");
    assert_eq!(commands.take(), [Command::Answer(AnswerAction::Close)]);
}

fn a_card_leaves_room_for_the_newest_caption() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, _) = panel(profile.path());
    let endless = "This never ends and ".repeat(40);
    let long = || {
        let lines = [
            (LINES[1].0, whole(LINES[1].1)),
            (LINES[2].0, whole(LINES[2].1)),
        ];
        said(&lines, "Newest words.")
    };
    let mut answer = found(Certainty::FoundInCode, &PROOFS);
    if let AnswerView::Ready { wording, .. } = &mut answer {
        wording.english = endless.as_str().into();
    }
    for size in SIZES {
        let highest = sized(size, said(&[(&endless, whole(&endless))], "Newest words."));
        panel.show(highest);
        let most = panel.height();
        panel.show(sized(size, answering(long(), answer.clone())));
        assert!(panel.height() <= most, "{size:?}: {}", panel.height());
        let card = card(&panel).unwrap().frame();
        let bottom = card.origin.y + card.size.height;
        assert!(bottom < panel.height() && card.size.height > 100.0);
        let shown = text_fields(&panel);
        let newest = shown
            .iter()
            .find(|it| it.stringValue().to_string() == "Newest words.");
        let clip = stage_of(newest.unwrap());
        let stage = stage_of_view(&clip);
        let end = clip.frame().origin.y + clip.frame().size.height;
        assert_eq!(end, stage.bounds().size.height, "{size:?}");
        assert!(stage.frame().origin.y + stage.frame().size.height < card.origin.y);
        picture(&panel, &format!("answer-long-{size:?}"));
    }
}

fn stage_of_view(view: &NSView) -> Retained<NSView> {
    // SAFETY: the views live as long as the panel.
    unsafe { view.superview() }.unwrap()
}

fn the_card_keeps_the_focus_and_hides_for_sharing() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, _) = panel(profile.path());
    let window = panel.window();
    keep_unseen(window);
    let show = |content: Content| panel.render(Presentation::Visible, content, 1);
    show(answering(asks(), looks()));
    assert!(window.isVisible());
    assert!(
        !panel.has_attention(),
        "no button takes the focus by itself"
    );
    run_loop(1.2);
    let stop = card_button(&panel, "Stop Looking");
    assert!(stop.acceptsFirstMouse(None));
    assert!(window.makeFirstResponder(Some(&stop)) && panel.has_attention());
    show(answering(asks(), found(Certainty::FoundInCode, &PROOFS)));
    assert!(
        panel.has_attention(),
        "the focus goes to a button that is there"
    );
    let copy = card_button(&panel, "Copy Answer");
    assert!(window.makeFirstResponder(Some(&copy)));
    let mut again = answering(asks(), found(Certainty::FoundInCode, &PROOFS));
    again.answer.source_missing = true;
    show(again);
    let focused: Option<Retained<AnyObject>> = window.firstResponder().map(Into::into);
    assert!(ptr::eq(&*focused.unwrap(), &****copy), "it stays there");

    let answer = || answering(asks(), found(Certainty::FoundInCode, &PROOFS));
    panel.render(Presentation::HiddenForSharing, answer(), 1);
    assert!(!window.isVisible());
    let main = MainThreadMarker::new().unwrap();
    let windows = NSApplication::sharedApplication(main).windows();
    let seen = windows.iter().filter(|it| it.isVisible());
    assert_eq!(seen.count(), 0, "nothing else shows it");
    show(answer());
    assert!(card_says(&panel).contains(&SAY.to_owned()), "it comes back");
}

fn the_panel_grows_with_the_text_size() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, _) = panel(profile.path());
    let mut sizes = Vec::new();
    for size in SIZES {
        let lines = [("Hello.", whole("Xin chào.")), ("Yes.", whole("Vâng."))];
        let content = sized(size, said(&lines, "And now"));
        keep_unseen(panel.window());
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

fn a_changed_setting_shows_on_a_visible_panel_at_once() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, _) = panel(profile.path());
    let window = panel.window();
    keep_unseen(window);
    let view = window.contentView().unwrap();
    let show = |style: CaptionStyle| {
        let content = Content {
            style,
            ..sample_line(0)
        };
        panel.render(Presentation::Visible, content, 1);
        assert!(window.isVisible());
        run_loop(0.1);
        let background = view.layer().unwrap().backgroundColor().unwrap();
        let alpha = CGColor::alpha(Some(&background));
        let words = names(&children(&view), "AXStaticText");
        (window.frame().size.width, (alpha * 100.0).round(), words)
    };
    let (english, vietnamese) = LINES[0];
    let usual = CaptionStyle::default();
    let words = |text: &str| vec![text.to_owned()];
    assert_eq!(show(usual), (440.0, 100.0, words(vietnamese)));
    picture(&panel, "line");
    let size = TextSize::XL;
    assert_eq!(
        show(CaptionStyle { size, ..usual }),
        (560.0, 100.0, words(vietnamese))
    );
    let workspace = NSWorkspace::sharedWorkspace();
    let solid = workspace.accessibilityDisplayShouldReduceTransparency()
        || workspace.accessibilityDisplayShouldIncreaseContrast();
    let seen = if solid { 100.0 } else { 80.0 };
    let opacity = Opacity::Percent80;
    assert_eq!(
        show(CaptionStyle { opacity, ..usual }),
        (440.0, seen, words(vietnamese))
    );
    let vietnamese = false;
    assert_eq!(
        show(CaptionStyle {
            vietnamese,
            ..usual
        }),
        (440.0, 100.0, words(english))
    );
}

// Forced by macOS: no process can turn these settings on for itself alone. This test gives a button
// the focus as AppKit does with "Keyboard navigation", and then through its accessibility, as Full
// Keyboard Access does a little later.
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
    keep_unseen(window);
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
    let as_full_keyboard_access = || {
        run_loop(0.3);
        // SAFETY: a plain setter of NSView.
        unsafe {
            let () = msg_send![&*hide, setAccessibilityFocused: true];
        }
    };

    let the_user_gets_the_focus = || {
        (0..50).any(|_| {
            run_loop(0.1);
            window.selectNextKeyView(None);
            panel.has_attention()
        })
    };

    for appearance in 1..=2 {
        panel.render(Presentation::Visible, shown.clone(), appearance);
        as_full_keyboard_access();
        assert!(window.isVisible());
        assert!(!panel.has_attention(), "appearance {appearance}");
        assert_eq!(hide.alphaValue(), 0.0);
        assert!(the_user_gets_the_focus(), "the user reaches the buttons");
        if appearance == 1 {
            let until_the_buttons_have_faded_in = 0.3;
            run_loop(until_the_buttons_have_faded_in);
            picture(&panel, "buttons");
        }
        panel.render(Presentation::HiddenByUser, shown.clone(), appearance);
        assert!(!window.isVisible() && !panel.has_attention());
    }
    let saved = message("Saved", Icon::Done, Controls::Outcome);
    let speaks = |content: &Content| panel.render(Presentation::Visible, content.clone(), 3);
    assert!(!speaks(&saved), "silent while it appears");
    assert!(!panel.has_attention(), "Saved leaves by itself");
    assert!(the_user_gets_the_focus(), "and waits for a user on Dismiss");
    let lost = message("Lost.", Icon::Warning, Controls::Outcome);
    assert!(speaks(&lost), "VoiceOver got it");
    assert!(!speaks(&lost), "once");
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
    panel.window().setFrameOrigin(NSPoint::new(300.0, 200.0));
    run_loop(0.1);
    assert_eq!(commands.borrow().len(), 1, "macOS moved it, not the user");
}

fn turnlilt_moves_no_held_panel_and_saves_no_move_of_its_own() {
    static IS_DOWN: AtomicBool = AtomicBool::new(true);
    let profile = tempfile::tempdir().unwrap();
    let (panel, commands) = panel(profile.path());
    let window = panel.window();
    keep_unseen(window);
    panel.use_mouse(|| IS_DOWN.load(Ordering::Relaxed));
    let moves = || {
        let is_move = |it: &&Command| **it == Command::PanelMoved;
        commands.borrow().iter().filter(is_move).count()
    };
    let release_and_expect = |expected: usize, reason: &str| {
        IS_DOWN.store(false, Ordering::Relaxed);
        for _ in 0..100 {
            run_loop(0.02);
            if moves() > 0 {
                break;
            }
        }
        assert_eq!(moves(), expected, "{reason}");
    };
    panel.render(Presentation::Visible, talk(9), 1);
    let place = window.frame();
    IS_DOWN.store(false, Ordering::Relaxed);
    window.setFrameOrigin(NSPoint::new(20.0, 20.0));
    IS_DOWN.store(true, Ordering::Relaxed);
    panel.render(Presentation::Visible, talk(9), 1);
    assert_eq!(window.frame(), place, "Turnlilt puts it back");
    release_and_expect(0, "the user did not move it");

    IS_DOWN.store(true, Ordering::Relaxed);
    window.setFrameOrigin(NSPoint::new(60.0, 60.0));
    let held = window.frame();
    panel.render(Presentation::Visible, sample_line(0), 1);
    assert_eq!(window.frame(), held, "the user holds it");
    release_and_expect(1, "the user moved it");
}

fn a_panel_that_leaves_keeps_its_last_words() {
    let profile = tempfile::tempdir().unwrap();
    let (panel, _) = panel(profile.path());
    keep_unseen(panel.window());
    panel.render(Presentation::Visible, sample_line(0), 1);
    let last = on_screen(&panel);
    assert!(!last.is_empty());
    panel.render(Presentation::NoMeeting, Content::default(), 2);
    assert!(!panel.window().isVisible());
    assert_eq!(on_screen(&panel), last);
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

fn a_new_keyboard_layout_is_heard_in_the_background() {
    let main = MainThreadMarker::new().unwrap();
    let _app = NSApplication::sharedApplication(main);
    let heard_by_no_other_app = format!("turnlilt-test-{}", std::process::id());
    let name = NSString::from_str(&heard_by_no_other_app);
    let heard = Rc::new(Cell::new(0));
    let count = Rc::clone(&heard);
    let observation = Observation::of_other_apps(main, &name, move || count.set(count.get() + 1));
    let center = NSDistributedNotificationCenter::defaultCenter();
    // SAFETY: a notification with a name and nothing else.
    let post = || unsafe { center.postNotificationName_object(&name, None) };
    // Forced by AppKit: it does this when an app that was active goes to the background.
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

fn status_item() -> (StatusItem, Reported) {
    let main = MainThreadMarker::new().unwrap();
    let _app = NSApplication::sharedApplication(main);
    let commands = Reported::default();
    let seen = Rc::clone(&commands);
    let item = StatusItem::new(main, move |command| seen.borrow_mut().push(command));
    (item, commands)
}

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
        projects: &ProjectChoice::default(),
        has_note: false,
        earlier: &Default::default(),
        presentation: Presentation::NoMeeting,
        is_shared: false,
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

fn the_menu_says_why_the_captions_are_hidden() {
    let (item, _) = status_item();
    let meeting = Menu {
        offers_stop: true,
        ..Menu::default()
    };
    for (presentation, said) in [
        (Presentation::Visible, false),
        (Presentation::HiddenForSharing, true),
        (Presentation::HiddenByUser, false),
    ] {
        item.render(&MenuState {
            meeting: &meeting,
            revision: 1,
            glyph: &Glyph::default(),
            next: None,
            projects: &ProjectChoice::default(),
            has_note: false,
            earlier: &Default::default(),
            presentation,
            is_shared: false,
            shortcut: None,
            fix_path: None,
            problem: None,
            is_open: true,
        });
        let rows = menu_rows(&item);
        let why = rows.iter().find(|(title, ..)| title == HIDDEN_FOR_SHARING);
        assert_eq!(why.is_some(), said, "{presentation:?}");
        assert!(why.is_none_or(|(_, _, enabled)| !enabled));
    }
}

// Forced by AppKit: when VoiceOver or another app reads the menu, it acts as if the menu had opened
// and closed, although the user sees nothing.
fn reading_the_closed_menu_does_nothing() {
    let (item, commands) = status_item();
    show_ending(&item, 9, Some("Saved · under 1 min"), false);
    // SAFETY: a menu answers with an array or nil.
    let lines: Option<Retained<NSArray<AnyObject>>> =
        unsafe { msg_send![item.menu(), accessibilityChildren] };
    assert!(lines.is_some_and(|lines| lines.count() > 0));
    assert_eq!(
        *commands.borrow(),
        [],
        "no meeting is offered, and nothing is dismissed"
    );
}

fn open_menu(item: &StatusItem) {
    let center = NSNotificationCenter::defaultCenter();
    // SAFETY: AppKit posts it on the main thread as here.
    unsafe {
        center.postNotificationName_object(NSMenuDidBeginTrackingNotification, Some(item.menu()));
    }
}

fn close_menu(item: &StatusItem) {
    let center = NSNotificationCenter::defaultCenter();
    // SAFETY: as above.
    unsafe {
        center.postNotificationName_object(NSMenuDidEndTrackingNotification, Some(item.menu()));
    }
}

type TitleStartAndEnabled = (String, f64, bool);

fn menu_rows(item: &StatusItem) -> Vec<TitleStartAndEnabled> {
    let height_without_a_view = 22.0;
    let mut y = 0.0;
    let items = item.menu().itemArray();
    let visible = items.iter().filter(|it| !it.isHidden());
    visible
        .map(|it| {
            let row = (it.title().to_string(), y, it.isEnabled());
            y += it
                .view()
                .map_or(height_without_a_view, |view| view.frame().size.height);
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
        projects: &ProjectChoice::default(),
        has_note: false,
        earlier: &Default::default(),
        presentation,
        is_shared: false,
        shortcut: None,
        fix_path: None,
        problem,
        is_open: true,
    });
}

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

static CLOSED_BY_TURNLILT: AtomicUsize = AtomicUsize::new(0);

define_class!(
    // SAFETY: the method takes and returns nothing, as in NSMenu. No ivars and no Drop, so the class
    // can take the place of NSMenu.
    #[unsafe(super(NSMenu))]
    #[thread_kind = MainThreadOnly]
    #[name = "TurnliltCountingMenu"]
    struct CountingMenu;

    impl CountingMenu {
        #[unsafe(method(cancelTracking))]
        fn cancel_tracking(&self) {
            CLOSED_BY_TURNLILT.fetch_add(1, Ordering::Relaxed);
        }
    }
);

fn a_new_warning_closes_the_menu_before_anyone_starts() {
    let (item, _) = status_item();
    let menu: *const NSMenu = item.menu();
    // SAFETY: the menu is a plain NSMenu, and the subclass has the same size.
    unsafe { ffi::object_setClass(menu.cast_mut().cast(), CountingMenu::class()) };
    let closed = || CLOSED_BY_TURNLILT.load(Ordering::Relaxed);
    let words = "There will be no transcript.";
    let warning = Menu {
        speech: Some(Speech {
            words: words.to_owned(),
            is_warning: true,
        }),
        ..idle(None)
    };
    show_menu(&item, &idle(None), None);
    open_menu(&item);
    show_menu(&item, &idle(Some("Getting the transcript ready…")), None);
    assert_eq!(closed(), 0, "no warning");
    show_menu(&item, &warning, None);
    assert_eq!(closed(), 1);
    close_menu(&item);

    show_menu(&item, &warning, None);
    assert!(menu_rows(&item).iter().any(|(title, ..)| title == words));
    open_menu(&item);
    show_menu(&item, &warning, None);
    assert_eq!(closed(), 1, "the user sees it already");
    close_menu(&item);
}

fn the_problem_of_the_meeting_hides_the_one_of_the_app() {
    let (item, _) = status_item();
    let of_the_app = |item: &StatusItem| {
        let rows = menu_rows(item).into_iter();
        rows.filter(|(title, ..)| title == "Of the app").count()
    };
    show_menu(&item, &idle(None), Some("Of the app"));
    assert_eq!(of_the_app(&item), 1);
    let meeting = Menu {
        problem: Some("Of the meeting".to_owned()),
        ..idle(None)
    };
    show_menu(&item, &meeting, Some("Of the app"));
    assert_eq!(of_the_app(&item), 0);
}

fn nothing_changes_in_an_open_menu() {
    let (item, commands) = status_item();
    let loading = idle(Some("Getting the transcript ready…"));
    for (first, then) in [
        (idle(None), &loading),
        (loading.clone(), &idle(None)),
        (recording(), &loading),
        (idle(None), &recording()),
    ] {
        show_menu(&item, then, Some("A problem"));
        let expected = menu_rows(&item);
        show_menu(&item, &first, None);
        let seen = menu_rows(&item);
        assert_ne!(seen, expected);
        open_menu(&item);
        show_menu(&item, then, Some("A problem"));
        assert_eq!(menu_rows(&item), seen);
        close_menu(&item);
        assert_eq!(commands.take(), [Command::MenuOpens, Command::MenuCloses]);
        show_menu(&item, then, Some("A problem"));
        assert_eq!(menu_rows(&item), expected);
    }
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

    show_ending(&item, 2, saved, false);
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
    keep_unseen(&window);
    window.orderFrontRegardless();
    assert!(window.isVisible() && app.windows().containsObject(&window));
    let options = LaunchOptions {
        profile: PathBuf::new(),
        sound: turnlilt_app::launch::Sound::None,
    };
    assert_eq!(Ui::new(options).quit(), QuitResponse::Quit);
    assert!(!window.isVisible());
}

fn keep_unseen(window: &NSWindow) {
    window.setAlphaValue(0.0);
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

fn press_hot_key() {
    const HOT_KEY_PRESSED: u32 = 5;
    let mut event = ptr::null_mut();
    // SAFETY: an event that is created, sent and released here on the main thread.
    unsafe {
        let class = u32::from_be_bytes(*b"keyb");
        let made = CreateEvent(ptr::null(), class, HOT_KEY_PRESSED, 0.0, 0, &mut event);
        assert_eq!(made, 0);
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
