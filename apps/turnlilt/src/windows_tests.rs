use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rune::rune_a11y::Live as Urgency;
use rune::{Key, KeyEvent, Runtime};
use turnlilt_capture_macos::{Report, Script};
use turnlilt_core::audio::CaptureInput;
use turnlilt_core::notes::NoteId;
use turnlilt_core::session::{Cutoff, Generation, Phase, Source};
use turnlilt_core::speech::{Speech, SpeechAnswer, SpeechEvent, SpeechSink};
use turnlilt_core::{Core, PanelEvent, Platform, Presentation};

use super::*;
use crate::capture::OpenCore;
use crate::library::Doomed;
use crate::note::{Content, SpeechState};
use crate::testing::{
    VoiceOver, app, app_with_workers, focused, recording_app, settle, until, words,
};
use crate::{sample, switch_question};

#[derive(Default)]
struct OneSentence(Mutex<Option<SpeechSink>>, Mutex<bool>);

impl OneSentence {
    fn say(&self, event: SpeechEvent) {
        self.0.lock().unwrap().as_ref().unwrap()(event);
    }

    fn revise(&self, revision: u32, end_frame: u64, text: &str, is_final: bool) {
        self.say(SpeechEvent::Revised {
            source: Source::Microphone,
            segment: 1,
            revision,
            end_frame,
            text: text.into(),
            language: None,
            is_final,
            at_pause: false,
        });
    }
}

impl Speech for OneSentence {
    fn prepare(&self, answer: SpeechAnswer) {
        answer(true);
    }

    fn release(&self) {}
    fn begin(&self, _: Generation, _: &[(Source, u32)], _: Option<&str>, sink: SpeechSink) {
        *self.0.lock().unwrap() = Some(sink);
    }

    fn feed(
        &self,
        _: Generation,
        source: Source,
        frame: u64,
        _: i64,
        _: Duration,
        samples: &[f32],
    ) {
        let mut begun = self.1.lock().unwrap();
        if source == Source::Microphone && !*begun {
            *begun = true;
            self.say(SpeechEvent::Opened {
                source,
                segment: 1,
                start_frame: frame,
            });
            self.revise(1, frame + samples.len() as u64, "Good", false);
        }
    }

    fn end_input(&self, _: Generation, _: Cutoff) {}

    fn stop(&self, _: Generation, cutoffs: &[Cutoff], _: Duration) {
        for cutoff in cutoffs {
            if cutoff.source == Source::Microphone {
                self.revise(2, cutoff.frames, "Good morning.", true);
            }
            self.say(SpeechEvent::Heard {
                source: cutoff.source,
                through_frame: cutoff.frames,
            });
        }
        self.say(SpeechEvent::Ended { complete: true });
    }
}

struct Talking(Arc<OneSentence>);

impl Platform for Talking {
    fn input(&self, _: Source, report: Report) -> Box<dyn CaptureInput> {
        let script = Script {
            tone: Some(440.0),
            ..Script::default()
        };
        turnlilt_capture_macos::synthetic(script, report)
    }

    fn now(&self) -> u64 {
        turnlilt_capture_macos::now()
    }

    fn speech(&self) -> Option<Arc<dyn Speech>> {
        Some(Arc::clone(&self.0) as Arc<dyn Speech>)
    }
}

#[test]
fn live_words_reach_the_note_and_keep_their_row_when_it_is_saved() {
    let profile = tempfile::tempdir().unwrap();
    let platform = Arc::new(Talking(Arc::default()));
    let opened = OpenCore::from(Core::open_with(profile.path(), platform).unwrap());
    let core = opened.share();
    let mut app = app(opened);
    let speech = |app: &Runtime<Ui>| {
        let row = app.state.note.rows().last().unwrap().clone();
        let Content::Speech { text, state, .. } = row.content else {
            panic!("no speech");
        };
        (row.key, text.as_str().to_owned(), state)
    };

    core.start_meeting(sample::destination(None).setup);
    until(&core, |state| {
        let words = state.transcript.as_ref();
        words.is_some_and(|words| !words.segments.is_empty())
    });
    app.update(|ui, tx| ui.refresh(tx));
    let (key, text, state) = speech(&app);
    assert_eq!((text.as_str(), state), ("Good", SpeechState::Open));

    core.stop_meeting();
    let ended = until(&core, |state| state.meeting.outcome.is_some());
    let note = ended.meeting.outcome.as_ref().unwrap().saved.note;
    app.update(|ui, tx| {
        ui.refresh(tx);
        ui.note.opened(core.note(&note).map(Some));
    });
    let saved = (key, "Good morning.".to_owned(), SpeechState::Settled);
    assert_eq!(speech(&app), saved);
}

#[test]
fn space_and_return_in_a_new_window_change_nothing() {
    type Open = fn(&mut Ui, &mut Tx);
    type Focused = &'static str;
    let windows: [(Open, Focused); 5] = [
        (|ui, tx| open(ui, tx, WindowId::Library), "home"),
        (|ui, tx| open(ui, tx, WindowId::Settings), "modifiers"),
        (|ui, tx| open(ui, tx, WindowId::Note), "transcript"),
        (|ui, tx| ui.panel_event(PanelEvent::Show, tx), "cancel"),
        (
            |ui, tx| switch_question::ask(ui, sample::destination(None), tx),
            "cancel",
        ),
    ];
    let profile = tempfile::tempdir().unwrap();
    let mut app = recording_app(profile.path());
    app.update(|ui, tx| {
        let share = PanelEvent::SharingStarted {
            share: "screen".into(),
        };
        ui.panel_event(share, tx);
    });
    let seen = |app: &Runtime<Ui>| {
        let state = app.state.core.as_ref().unwrap().state();
        let meeting = (state.meeting.phase, state.meeting.generation);
        (meeting, state.preferences.clone(), state.panel.presentation)
    };
    let before = seen(&app);
    assert_eq!(before.0.0, Phase::Recording);
    assert_ne!(before.2, Presentation::Visible);
    for navigation in [true, false] {
        for key in [Key::Text(" ".into()), Key::Enter] {
            for (open, first) in windows {
                app.update(|ui, tx| {
                    ui.keyboard_navigation = if navigation { || true } else { || false };
                    open(ui, tx);
                });
                app.frame(0.0);
                let shown = app.shared_window_keys();
                assert_eq!(shown.len(), 1);
                let shown = shown[0].to_owned();
                app.with_window(&shown, |window| {
                    window.frame(0.0);
                    window.frame(0.0);
                    let is_question = first == "cancel";
                    let expected = (navigation || is_question).then_some(first);
                    assert_eq!(focused(window).as_deref(), expected, "{shown}");
                    window.key(KeyEvent::from(key.clone()));
                    window.frame(0.0);
                });
                app.frame(0.0);
                assert_eq!(seen(&app), before, "{key:?} in {shown}");
                app.request_close_window(&shown);
                app.frame(0.0);
                assert!(app.shared_window_keys().is_empty(), "{shown} is closed");
            }
        }
    }
}

#[test]
fn choosing_settings_again_brings_the_open_window_to_the_front() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = recording_app(profile.path());
    let choose = |app: &mut Runtime<Ui>| {
        app.update(|ui, tx| open(ui, tx, WindowId::Settings));
        app.frame(0.0);
        assert_eq!(app.shared_window_keys(), ["settings"]);
    };
    choose(&mut app);
    let go_to_the_call = |window: &mut Runtime<Ui>| window.window_focus(false);
    app.with_window("settings", go_to_the_call);
    assert_eq!(app.focused_window_key(), None);
    choose(&mut app);
    assert_eq!(app.focused_window_key(), Some("settings"));
    app.request_close_window("settings");
    app.frame(0.0);
    assert!(app.shared_window_keys().is_empty());
    choose(&mut app);
}

#[test]
fn a_closed_question_keeps_the_meeting() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = recording_app(profile.path());
    let recorded = |app: &Runtime<Ui>| {
        let state = app.state.core.as_ref().unwrap().state();
        (
            state.meeting.phase,
            state.meeting.generation,
            state.meeting.switch.clone(),
        )
    };
    let before = recorded(&app);
    app.update(|ui, tx| switch_question::ask(ui, sample::destination(None), tx));
    app.frame(0.0);
    let question = app.shared_window_keys()[0].to_owned();
    app.request_close_window(&question);
    app.frame(0.0);
    assert!(app.shared_window_keys().is_empty() && app.state.leaving.is_none());
    assert_eq!(recorded(&app), before);
    assert_eq!(before.0, Phase::Recording);
}

fn failed_delete(app: &mut Runtime<Ui>, window: WindowId) -> Vec<(WindowId, bool, usize)> {
    const SHOWN: [WindowId; 2] = [WindowId::Library, WindowId::Note];
    let message = "Couldn’t delete it. Try again.";
    let frame = |app: &mut Runtime<Ui>, id: WindowId| {
        app.frame(0.0);
        app.with_window(id.key(), |window| window.frame(0.0));
    };
    let unknown = Doomed::Note(NoteId([9; 16]));
    app.update(|ui, _| ui.ask_to_delete(window, unknown));
    for id in SHOWN {
        frame(app, id);
        app.with_window(id.key(), settle);
    }
    let mut listeners = SHOWN.map(|id| {
        (
            id,
            app.with_window(id.key(), |it| VoiceOver::listen(it))
                .unwrap(),
        )
    });
    app.state.show_problem(window, None);
    app.with_window(window.key(), |window| window.click("confirm"));
    let mut seen = Vec::new();
    let late = Instant::now() + Duration::from_secs(20);
    let mut frames_left = 10;
    while frames_left > 0 {
        assert!(Instant::now() < late, "no answer");
        frames_left -= usize::from(app.state.library.problem().is_some());
        for (id, voiceover) in &mut listeners {
            frame(app, *id);
            let (moved, news) = app
                .with_window(id.key(), |window| voiceover.hears(window))
                .unwrap();
            let said = news
                .iter()
                .filter(|(_, urgency, words)| words == message && *urgency == Urgency::Polite);
            seen.push((*id, moved, said.count()));
        }
    }
    for id in SHOWN {
        let words = app.with_window(id.key(), |window| words(window)).unwrap();
        assert!(words.iter().any(|it| it == message), "{id:?} shows it");
    }
    seen
}

#[test]
fn a_failure_is_said_once_where_the_user_acted_and_after_the_keyboard_moved() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = app_with_workers(profile.path());
    for id in [WindowId::Library, WindowId::Note] {
        app.update(|ui, tx| open(ui, tx, id));
        app.frame(0.0);
    }
    for acted in [WindowId::Library, WindowId::Library, WindowId::Note] {
        let seen = failed_delete(&mut app, acted);
        let said: Vec<_> = seen.iter().filter(|it| it.2 > 0).collect();
        assert_eq!(said, [&(acted, false, 1)]);
        let moved = seen.iter().position(|it| it.0 == acted && it.1);
        let said = seen.iter().position(|it| it.2 > 0);
        assert!(moved.is_some() && moved < said, "{moved:?} {said:?}");
    }
}

#[test]
fn what_a_closed_window_did_not_say_is_never_said_when_it_opens_again() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = app_with_workers(profile.path());
    let unsaid = |app: &Runtime<Ui>| app.state.unsaid.map(|it| it.window);
    app.update(|ui, tx| open(ui, tx, WindowId::Library));
    app.frame(0.0);
    app.update(|ui, _| ui.say(WindowId::Note, "Lost."));
    assert_eq!(
        unsaid(&app),
        Some(WindowId::Library),
        "the one that is open"
    );
    app.request_close_window(WindowId::Library.key());
    app.frame(0.0);
    assert_eq!(unsaid(&app), None);
    app.update(|ui, _| ui.say(WindowId::Library, "Lost."));
    app.update(|ui, tx| open(ui, tx, WindowId::Library));
    assert_eq!(unsaid(&app), None);
}

#[test]
fn closing_settings_saves_the_instruction_and_opening_it_again_takes_no_keyboard() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = app_with_workers(profile.path());
    let show = |app: &mut Runtime<Ui>| {
        app.update(|ui, tx| {
            ui.keyboard_navigation = || false;
            open(ui, tx, WindowId::Settings);
        });
        app.frame(0.0);
        app.with_window("settings", settle);
    };
    show(&mut app);
    app.with_window("settings", |window| {
        window.update(|_, tx| tx.scroll_into_view("instruction"));
        settle(window);
        window.click("instruction");
        window.key(KeyEvent::from(Key::Text("Keep it short.".into())));
        settle(window);
    });
    app.request_close_window("settings");
    app.frame(0.0);
    let core = app.state.core.as_ref().unwrap().share();
    let saved = until(&core, |it| {
        !it.preferences.answers.instruction.as_str().is_empty()
    });
    assert_eq!(
        saved.preferences.answers.instruction.as_str(),
        "Keep it short."
    );
    show(&mut app);
    let focus = app.with_window("settings", |window| focused(window));
    assert_eq!(focus, Some(None));
}
