use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use rune::{Env, QuitReason, Runtime};
use turnlilt_capture_macos::{Report, Script};
use turnlilt_core::answers::AnswerView;
use turnlilt_core::audio::{CaptureInput, InputProblem};
use turnlilt_core::caption::{Translate, TranslateSink, TranslationRequest};
use turnlilt_core::captions::{Caption, Vietnamese};
use turnlilt_core::session::{Cutoff, Source};
use turnlilt_core::speech::{Speech, SpeechAnswer, SpeechEvent, SpeechSink, SpeechState};
use turnlilt_core::transcript::SegmentId;
use turnlilt_core::{Core, Platform, UserText};

use super::*;
use crate::sample::Outages;
use crate::testing::{
    app, app_with_a_slow_switch, app_with_workers, recording_app, recording_core, saved_ui, ui,
    until,
};

fn choose_a_project(core: &Core, code: &std::path::Path) {
    let project = core.create_project_from(code).unwrap();
    core.choose_project(Some(project)).unwrap();
}

fn assert_ended_well(core: Arc<Core>, profile: &std::path::Path, route: &str) {
    let state = core.state();
    assert!(state.may_exit, "{route}: the core was told to quit");
    assert!(!state.meeting.indicator, "{route}: the inputs are closed");
    drop(core);
    let recovered = Core::open(profile).unwrap().state().recovered.clone();
    assert_eq!(recovered, [], "{route}: the meeting was saved");
}

#[test]
fn every_way_out_quits_the_core_first() {
    type End = fn(Runtime<Ui>) -> Option<Runtime<Ui>>;
    fn quit(mut app: Runtime<Ui>, reason: QuitReason) -> Option<Runtime<Ui>> {
        assert_eq!(app.request_quit(reason), QuitResponse::Quit);
        assert!(app.state.core.is_none());
        Some(app)
    }
    let routes: [(&str, End); 3] = [
        ("Quit", |app| quit(app, QuitReason::User)),
        ("Logout", |app| quit(app, QuitReason::SessionEnd)),
        ("Rune panics or cannot start", |app| {
            drop(app);
            None
        }),
    ];
    for (route, end) in routes {
        let profile = tempfile::tempdir().unwrap();
        let app = recording_app(profile.path());
        let core = app.state.core.as_ref().unwrap().share();
        let app = end(app);
        assert_ended_well(core, profile.path(), route);
        drop(app);
    }
}

#[test]
fn a_profile_that_opens_after_quit_is_closed_again() {
    let (other, profile) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = recording_app(other.path());
    let core = recording_core(profile.path());
    let shared = core.share();
    app.update(|ui, tx| {
        ui.quit();
        ui.opened(Ok(core), tx);
        assert!(ui.core.is_none());
    });
    assert_ended_well(shared, profile.path(), "Quit during the launch");
}

#[test]
fn a_save_that_hangs_keeps_neither_the_inputs_open_nor_the_app_running() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = recording_app(profile.path());
    let core = app.state.core.as_ref().unwrap().share();
    let saver = Saver::new(Arc::clone(&core)).unwrap();
    let (go_on, wait) = mpsc::channel::<()>();
    let (starts, started) = mpsc::channel();
    let hang = move |_: &Core| {
        starts.send(()).unwrap();
        wait.recv()
    };
    saver.save(hang, |_| {});
    started.recv().unwrap();
    app.state.saver = Some(saver);
    let (closes, closed) = mpsc::channel();
    let (watched, asked) = (Arc::downgrade(&core), Instant::now());
    let _subscription = core.on_change(move || {
        let core = watched.upgrade();
        if core.is_some_and(|core| !core.state().meeting.indicator) {
            let _ = closes.send(asked.elapsed());
        }
    });
    assert_eq!(app.request_quit(QuitReason::User), QuitResponse::Quit);
    let closed = closed.recv().unwrap();
    let sooner_than_the_app_waits_for_a_save = Duration::from_secs(4);
    assert!(closed < sooner_than_the_app_waits_for_a_save, "{closed:?}");
    let state = core.state();
    assert!(state.may_exit && !state.meeting.indicator);
    drop(go_on);
}

#[test]
fn a_search_that_hangs_holds_back_no_save() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = app_with_workers(profile.path());
    let core = app.state.core.as_ref().unwrap().share();
    let (go_on, wait) = mpsc::channel::<()>();
    let (starts, started) = mpsc::channel();
    let hang = move |_: &Core| {
        starts.send(()).unwrap();
        wait.recv()
    };
    app.state.reader.as_ref().unwrap().save(hang, |_| {});
    started.recv().unwrap();
    app.update(|ui, _| ui.set_keep_audio(KeepAudio::Days7));
    until(&core, |state| {
        state.preferences.keep_audio == KeepAudio::Days7
    });
    drop(go_on);
}

#[test]
fn the_core_also_quits_when_nothing_asks() {
    let profile = tempfile::tempdir().unwrap();
    let spec = AppSpec::new("Turnlilt", (100.0, 100.0), saved_ui, |_, _| el());
    let leaves_only_on_quit = |_: &mut Ui, _: &mut Tx| QuitResponse::Quit;
    let app = quits(App::new(spec)).on_quit_request(leaves_only_on_quit);
    let mut app = app.headless_runtime((100.0, 100.0), Env::default());
    app.state.core = Some(recording_core(profile.path()));
    let core = app.state.core.as_ref().unwrap().share();
    assert_eq!(app.request_quit(QuitReason::User), QuitResponse::Quit);
    assert!(app.state.core.is_none());
    assert_ended_well(core, profile.path(), "on_quit");
}

#[test]
fn nothing_opens_after_quit() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = recording_app(profile.path());
    app.update(|ui, tx| {
        ui.quit();
        ui.run(Command::Settings, tx);
    });
    assert!(app.state.settings_window.is_none());
}

#[test]
fn keep_recording_gives_up_the_switch() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = app_with_a_slow_switch(profile.path());
    let meeting = |app: &Runtime<Ui>| app.state.state.as_ref().unwrap().meeting.clone();
    let (from, title) = app.state.recording().unwrap();
    let to = sample::destination(Some(&title));
    app.update(|ui, tx| ui.switch_meeting(from, to, tx));
    assert!(meeting(&app).switch.is_some());
    app.update(|ui, tx| ui.run(Command::KeepRecording, tx));
    let kept = meeting(&app);
    assert!(kept.switch.is_none());
    assert_eq!((kept.phase, kept.generation), (Phase::Recording, from));
}

struct NoAccess;

impl Platform for NoAccess {
    fn input(&self, _: Source, report: Report) -> Box<dyn CaptureInput> {
        let script = Script {
            check: Err(InputProblem::Denied),
            ..Script::default()
        };
        turnlilt_capture_macos::synthetic(script, report)
    }

    fn now(&self) -> u64 {
        turnlilt_capture_macos::now()
    }
}

#[test]
fn a_problem_goes_once_its_page_of_system_settings_is_open() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = Runtime::new(
        ui(profile.path()),
        |_, _| el(),
        (100.0, 100.0),
        Env::default(),
    );
    let core = Core::open_with(profile.path(), Arc::new(NoAccess)).map(OpenCore::from);
    app.update(|ui, tx| {
        ui.options.sound = Sound::Real;
        ui.opened(core, tx);
        ui.run(Command::Start, tx);
    });
    let problem = |app: &Runtime<Ui>| {
        let state = app.state.core.as_ref().unwrap().state();
        state.meeting.problem.clone()
    };
    let late = Instant::now() + Duration::from_secs(20);
    while problem(&app).is_none() {
        assert!(Instant::now() < late, "Start did not fail");
        std::thread::sleep(Duration::from_millis(1));
    }
    app.update(|ui, tx| {
        ui.refresh(tx);
        ui.open_settings_page = |_| false;
        ui.run(Command::Fix, tx);
    });
    assert!(problem(&app).is_some() && app.state.refused == Some(Fix::MicrophoneAccess));
    app.update(|ui, tx| {
        ui.open_settings_page = |_| true;
        ui.run(Command::Fix, tx);
    });
    assert!(problem(&app).is_none() && app.state.refused.is_none());
}

#[test]
fn a_menu_that_can_start_a_meeting_gets_the_engine_ready() {
    let profile = tempfile::tempdir().unwrap();
    let options = LaunchOptions {
        profile: profile.path().to_owned(),
        sound: Sound::MadeUp,
    };
    let opened = open_core(&options, Outages::default()).unwrap();
    let core = opened.share();
    let mut app = app(opened);
    assert_eq!(core.state().speech, SpeechState::Loading, "nobody asked");
    app.update(|ui, tx| ui.run(Command::MenuOpens, tx));
    until(&core, |state| state.speech == SpeechState::Ready);
}

struct Rests {
    ahead: Arc<AtomicU64>,
    released: Arc<AtomicBool>,
}

impl Platform for Rests {
    fn input(&self, _: Source, report: Report) -> Box<dyn CaptureInput> {
        turnlilt_capture_macos::synthetic(Script::default(), report)
    }

    fn now(&self) -> u64 {
        turnlilt_capture_macos::now() + self.ahead.load(Ordering::Relaxed)
    }

    fn speech(&self) -> Option<Arc<dyn Speech>> {
        Some(Arc::new(Resting(Arc::clone(&self.released))))
    }
}

struct Resting(Arc<AtomicBool>);

impl Speech for Resting {
    fn prepare(&self, answer: SpeechAnswer) {
        answer(true);
    }

    fn release(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    fn begin(&self, _: Generation, _: &[(Source, u32)], _: Option<&str>, _: SpeechSink) {}
    fn feed(&self, _: Generation, _: Source, _: u64, _: i64, _: Duration, _: &[f32]) {}
    fn end_input(&self, _: Generation, _: Cutoff) {}
    fn stop(&self, _: Generation, _: &[Cutoff], _: Duration) {}
}

#[test]
fn the_engine_rests_only_after_the_menu_closed_without_a_start() {
    let profile = tempfile::tempdir().unwrap();
    let (ahead, released) = <(Arc<AtomicU64>, Arc<AtomicBool>)>::default();
    let platform = Rests {
        ahead: Arc::clone(&ahead),
        released: Arc::clone(&released),
    };
    let opened = OpenCore::from(Core::open_with(profile.path(), Arc::new(platform)).unwrap());
    let core = opened.share();
    let mut app = app(opened);
    let rests = |most_looks: u32| {
        (0..most_looks).any(|_| {
            let two_minutes = 120_000_000_000;
            ahead.fetch_add(two_minutes, Ordering::Relaxed);
            core.woke();
            std::thread::sleep(Duration::from_millis(5));
            released.load(Ordering::Relaxed)
        })
    };
    app.update(|ui, tx| ui.run(Command::MenuOpens, tx));
    until(&core, |state| state.speech == SpeechState::Ready);
    assert!(!rests(20), "the menu still offers a meeting");
    app.update(|ui, tx| ui.run(Command::MenuCloses, tx));
    assert!(rests(1000), "the engine keeps its memory");
}

#[test]
fn a_changed_setting_does_not_count_for_the_running_meeting() {
    let profile = tempfile::tempdir().unwrap();
    let mut app = recording_app(profile.path());
    let core = app.state.core.as_ref().unwrap().share();
    assert!(!app.state.keeps_audio());
    core.set_keep_audio(KeepAudio::Days7).unwrap();
    until(&core, |state| {
        state.preferences.keep_audio == KeepAudio::Days7
    });
    app.update(|ui, tx| ui.refresh(tx));
    assert!(!app.state.keeps_audio());
}

struct Noting(Arc<Mutex<Vec<Source>>>);

impl Platform for Noting {
    fn input(&self, source: Source, report: Report) -> Box<dyn CaptureInput> {
        self.0.lock().unwrap().push(source);
        turnlilt_capture_macos::synthetic(Script::default(), report)
    }

    fn now(&self) -> u64 {
        turnlilt_capture_macos::now()
    }
}

#[test]
fn only_start_opens_the_inputs_and_it_opens_both() {
    for sound in [Sound::Real, Sound::None] {
        let profile = tempfile::tempdir().unwrap();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let platform = Arc::new(Noting(Arc::clone(&asked)));
        let core = Core::open_with(profile.path(), platform).map(OpenCore::from);
        let mut app = Runtime::new(
            ui(profile.path()),
            |_, _| el(),
            (100.0, 100.0),
            Env::default(),
        );
        app.update(|ui, tx| {
            ui.options.sound = sound;
            ui.opened(core, tx);
            ui.run(Command::MenuOpens, tx);
            ui.run(Command::MenuCloses, tx);
        });
        let core = app.state.core.as_ref().unwrap().share();
        assert_eq!(core.state().meeting.phase, Phase::Idle);
        assert!(asked.lock().unwrap().is_empty(), "nobody clicked Start");
        app.update(|ui, tx| ui.run(Command::Start, tx));
        if sound == Sound::None {
            assert_eq!(app.state.problem().as_deref(), Some(messages::NO_INPUTS));
            assert_eq!(core.state().meeting.phase, Phase::Idle);
            continue;
        }
        let state = until(&core, |state| state.meeting.phase == Phase::Recording);
        let title = state.meeting.meeting.as_ref().unwrap().title.clone();
        assert_eq!(title.as_str(), "Meeting");
        let asked = asked.lock().unwrap();
        for source in [Source::Microphone, Source::SystemAudio] {
            assert!(asked.contains(&source), "{source:?}");
        }
    }
}

#[derive(Default)]
struct Loaded {
    prepared: AtomicU64,
    released: AtomicU64,
}

impl Translate for Loaded {
    fn prepare(&self, _: TranslateSink) {
        self.prepared.fetch_add(1, Ordering::Relaxed);
    }

    fn release(&self) {
        self.released.fetch_add(1, Ordering::Relaxed);
    }

    fn translate(&self, _: TranslationRequest) {}
    fn stop(&self) {}
}

struct Translates(Arc<Loaded>);

impl Platform for Translates {
    fn input(&self, _: Source, report: Report) -> Box<dyn CaptureInput> {
        turnlilt_capture_macos::synthetic(Script::default(), report)
    }

    fn now(&self) -> u64 {
        turnlilt_capture_macos::now()
    }

    fn translator(&self) -> Option<Arc<dyn Translate>> {
        Some(Arc::clone(&self.0) as _)
    }
}

#[test]
fn a_launch_that_cannot_record_loads_no_caption_model() {
    for (sound, loads) in [(Sound::Real, 1), (Sound::None, 0)] {
        let profile = tempfile::tempdir().unwrap();
        let translator = Arc::new(Loaded::default());
        let platform = Arc::new(Translates(Arc::clone(&translator)));
        let core = Core::open_with(profile.path(), platform).map(OpenCore::from);
        let mut app = Runtime::new(saved_ui(), |_, _| el(), (100.0, 100.0), Env::default());
        app.update(|ui, tx| {
            ui.options.sound = sound;
            ui.opened(core, tx);
        });
        let prepared = translator.prepared.load(Ordering::Relaxed);
        assert_eq!(prepared, loads, "{sound:?}");
    }
}

#[test]
fn quit_gives_the_memory_of_the_translator_back() {
    let profile = tempfile::tempdir().unwrap();
    let translator = Arc::new(Loaded::default());
    let mut app = recording_app(profile.path());
    app.update(|ui, tx| {
        ui.captioner = Captioner::new(Some(Arc::clone(&translator) as _));
        ui.refresh(tx);
    });
    let released = || translator.released.load(Ordering::Relaxed);
    assert_eq!(released(), 0, "the meeting still records");
    assert_eq!(app.request_quit(QuitReason::User), QuitResponse::Quit);
    assert_eq!(released(), 1);
    assert_eq!(
        Arc::strong_count(&translator),
        1,
        "the worker ends its helper before the app exits only if nothing else keeps it"
    );
}

#[derive(Default)]
struct TwoSentences {
    sink: Mutex<Option<SpeechSink>>,
    opened: AtomicBool,
}

impl TwoSentences {
    fn say(&self, event: SpeechEvent) {
        if let Some(sink) = &*self.sink.lock().unwrap() {
            sink(event);
        }
    }

    fn text(&self, revision: u32, end_frame: u64, text: &str, is_final: bool) {
        self.say(SpeechEvent::Revised {
            source: Source::SystemAudio,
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

impl Speech for TwoSentences {
    fn prepare(&self, answer: SpeechAnswer) {
        answer(true);
    }

    fn release(&self) {}

    fn begin(&self, _: Generation, _: &[(Source, u32)], _: Option<&str>, sink: SpeechSink) {
        *self.sink.lock().unwrap() = Some(sink);
        self.say(SpeechEvent::Engine { works: true });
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
        if source == Source::SystemAudio && !self.opened.swap(true, Ordering::Relaxed) {
            self.say(SpeechEvent::Opened {
                source,
                segment: 1,
                start_frame: frame,
            });
            let end = frame + samples.len() as u64;
            self.text(1, end, "We ship it on Friday. The budget", false);
        }
    }

    fn end_input(&self, _: Generation, _: Cutoff) {}

    fn stop(&self, _: Generation, cutoffs: &[Cutoff], _: Duration) {
        let mut ends = cutoffs.iter();
        if let Some(end) = ends.find(|it| it.source == Source::SystemAudio) {
            let text = "We ship it on Friday. The budget is too high.";
            self.text(2, end.frames, text, true);
        }
        for &Cutoff { source, frames } in cutoffs {
            self.say(SpeechEvent::Heard {
                source,
                through_frame: frames,
            });
        }
        self.say(SpeechEvent::Ended { complete: true });
    }
}

struct Talks(Arc<TwoSentences>);

impl Platform for Talks {
    fn input(&self, _: Source, report: Report) -> Box<dyn CaptureInput> {
        turnlilt_capture_macos::synthetic(Script::default(), report)
    }

    fn now(&self) -> u64 {
        turnlilt_capture_macos::now()
    }

    fn speech(&self) -> Option<Arc<dyn Speech>> {
        Some(Arc::clone(&self.0) as _)
    }
}

#[derive(Default)]
struct Asked(Mutex<Vec<TranslationRequest>>);

impl Translate for Asked {
    fn prepare(&self, _: TranslateSink) {}
    fn release(&self) {}

    fn translate(&self, request: TranslationRequest) {
        self.0.lock().unwrap().push(request);
    }

    fn stop(&self) {}
}

impl Asked {
    fn answer(&self, app: &mut Runtime<Ui>, sentence: &str) {
        let request = self.0.lock().unwrap().pop().unwrap();
        assert_eq!(request.text.as_str(), sentence);
        let text = format!("VI {sentence}").into();
        let line = request.line;
        app.update(|ui, _| ui.translated(TranslationEvent::Translated { line, text }));
    }
}

const FIRST: &str = "We ship it on Friday.";
const SECOND: &str = "The budget is too high.";

fn just_stopped(profile: &std::path::Path) -> (Runtime<Ui>, Arc<Asked>, NoteId) {
    let platform = Arc::new(Talks(Arc::default()));
    let opened = OpenCore::from(Core::open_with(profile, platform).unwrap());
    let core = opened.share();
    let asked = Arc::new(Asked::default());
    let mut app = app(opened);
    app.state.captioner = Captioner::new(Some(Arc::clone(&asked) as _));
    core.start_meeting(crate::sample::destination(None).setup);
    until(&core, |state| {
        let words = state.transcript.as_ref();
        state.meeting.phase == Phase::Recording && words.is_some_and(|it| !it.segments.is_empty())
    });
    app.update(Ui::refresh);
    app.update(|ui, _| ui.translated(TranslationEvent::Ready));
    asked.answer(&mut app, FIRST);

    core.stop_meeting();
    let state = until(&core, |state| state.meeting.outcome.is_some());
    app.update(Ui::refresh);
    let id = state.meeting.outcome.as_ref().unwrap().saved.note;
    let note = core.note(&id).map(Some);
    app.update(|ui, _| ui.finish_translations(&note));
    (app, asked, id)
}

fn vietnamese(core: &Core, note: &NoteId) -> Vec<(String, Option<String>)> {
    let note = core.note(note).unwrap();
    let sentences = note.sentences[0].iter();
    let text = |it: &UserText| it.as_str().trim().to_owned();
    sentences
        .map(|it| (text(&it.english), it.vietnamese.as_ref().map(text)))
        .collect()
}

#[test]
fn a_sentence_that_waits_at_stop_gets_its_vietnamese_into_the_note() {
    let profile = tempfile::tempdir().unwrap();
    let (mut app, asked, note) = just_stopped(profile.path());
    asked.answer(&mut app, SECOND);
    assert_eq!(app.request_quit(QuitReason::User), QuitResponse::Quit);
    let core = Core::open(profile.path()).unwrap();
    let both = [FIRST, SECOND].map(|it| (it.to_owned(), Some(format!("VI {it}"))));
    assert_eq!(vietnamese(&core, &note), both);
}

#[test]
fn quit_right_after_stop_keeps_what_is_translated_and_waits_for_nothing_else() {
    let profile = tempfile::tempdir().unwrap();
    let (mut app, _asked, note) = just_stopped(profile.path());
    let asked_at = std::time::Instant::now();
    assert_eq!(app.request_quit(QuitReason::User), QuitResponse::Quit);
    assert!(asked_at.elapsed() < Duration::from_secs(5));
    let core = Core::open(profile.path()).unwrap();
    let expected = [
        (FIRST.to_owned(), Some(format!("VI {FIRST}"))),
        (SECOND.to_owned(), None),
    ];
    assert_eq!(vietnamese(&core, &note), expected);
}

#[test]
fn a_shared_screen_hides_the_panel_from_the_first_moment_until_the_user_says_yes() {
    static CAPTURED: AtomicBool = AtomicBool::new(true);
    let profile = tempfile::tempdir().unwrap();
    let mut app = app(Core::open(profile.path()).unwrap().into());
    app.state.is_screen_captured = || Some(CAPTURED.load(Ordering::Relaxed));
    let shown = |app: &mut Runtime<Ui>, event: Option<PanelEvent>| {
        app.update(|ui, tx| match event {
            Some(event) => ui.panel_event(event, tx),
            None => ui.run(Command::ShareDue, tx),
        });
        app.state.panel.presentation
    };
    let meeting = |name: &str| name.to_owned();
    app.update(Ui::refresh);
    let start = PanelEvent::MeetingStarted {
        meeting: meeting("a"),
    };
    assert_eq!(shown(&mut app, Some(start)), Presentation::HiddenForSharing);
    shown(&mut app, Some(PanelEvent::Show));
    let warning = app.state.panel.warning.expect("Show asks first");
    let yes = PanelEvent::ConfirmShow { warning };
    assert_eq!(shown(&mut app, Some(yes)), Presentation::Visible);
    assert_eq!(
        shown(&mut app, None),
        Presentation::Visible,
        "for this share"
    );
    CAPTURED.store(false, Ordering::Relaxed);
    assert_eq!(shown(&mut app, None), Presentation::Visible);
    CAPTURED.store(true, Ordering::Relaxed);
    assert_eq!(
        shown(&mut app, None),
        Presentation::HiddenForSharing,
        "the next share needs its own yes"
    );
    let core = app.state.core.as_ref().unwrap().share();
    core.set_captions(CaptionStyle {
        hides_while_shared: false,
        ..CaptionStyle::default()
    })
    .unwrap();
    app.update(Ui::refresh);
    shown(&mut app, None);
    std::thread::sleep(ENDS_AFTER);
    assert_eq!(shown(&mut app, None), Presentation::Visible, "turned off");

    let end = PanelEvent::MeetingEnded {
        meeting: meeting("a"),
    };
    assert_eq!(shown(&mut app, Some(end)), Presentation::NoMeeting);
    core.set_captions(CaptionStyle::default()).unwrap();
    app.update(Ui::refresh);
    app.update(Ui::refresh);
    CAPTURED.store(false, Ordering::Relaxed);
    app.update(Ui::refresh);
    let start = PanelEvent::MeetingStarted {
        meeting: meeting("b"),
    };
    assert_eq!(
        shown(&mut app, Some(start)),
        Presentation::Visible,
        "an old share does not hide the next meeting"
    );
}

#[test]
fn a_share_counts_when_the_user_hid_the_captions_and_when_they_stay() {
    static CAPTURED: AtomicBool = AtomicBool::new(false);
    let profile = tempfile::tempdir().unwrap();
    let mut app = app(Core::open(profile.path()).unwrap().into());
    app.state.is_screen_captured = || Some(CAPTURED.load(Ordering::Relaxed));
    let meeting = "a".to_owned();
    app.update(|ui, tx| ui.panel_event(PanelEvent::MeetingStarted { meeting }, tx));
    app.update(|ui, tx| ui.panel_event(PanelEvent::Hide, tx));
    assert!(!app.state.is_shared());
    CAPTURED.store(true, Ordering::Relaxed);
    app.update(|ui, tx| ui.run(Command::ShareDue, tx));
    assert_eq!(
        app.state.panel.presentation,
        Presentation::HiddenByUser,
        "Hide wins"
    );
    assert!(app.state.is_shared());

    CAPTURED.store(false, Ordering::Relaxed);
    app.update(|ui, tx| ui.run(Command::ShareDue, tx));
    assert!(!app.state.is_shared());
    let core = app.state.core.as_ref().unwrap().share();
    core.set_captions(CaptionStyle {
        hides_while_shared: false,
        ..CaptionStyle::default()
    })
    .unwrap();
    app.update(Ui::refresh);
    CAPTURED.store(true, Ordering::Relaxed);
    app.update(|ui, tx| ui.run(Command::MenuOpens, tx));
    assert!(app.state.is_shared(), "also without Hide while sharing");
}

#[derive(Default)]
struct Forgets {
    times: AtomicU64,
    asked: AtomicU64,
}

impl turnlilt_core::answers::Answerer for Forgets {
    fn listen(&self, _: AnswerSink) {}
    fn ask(&self, _: turnlilt_core::answers::Question) {
        self.asked.fetch_add(1, Ordering::Relaxed);
    }

    fn stop(&self) {}

    fn forget(&self) {
        self.times.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn quit_forgets_the_project_of_the_answers() {
    let (profile, project) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let core = recording_core(profile.path());
    choose_a_project(&core, project.path());
    core.set_answers_on(true).unwrap();
    let answerer = Arc::new(Forgets::default());
    let forgotten = || answerer.times.load(Ordering::Relaxed);
    let mut app = app(core);
    app.update(|ui, tx| {
        ui.answering = Answering::new(Some(Arc::clone(&answerer) as _));
        ui.refresh(tx);
        assert!(ui.answering.card(Instant::now()).is_possible);
    });
    let before = forgotten();
    assert_eq!(app.request_quit(QuitReason::User), QuitResponse::Quit);
    assert_eq!(forgotten(), before + 1);
}

#[test]
fn a_change_that_the_app_has_not_heard_of_counts_before_anything_is_sent() {
    let (profile, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let opened =
        OpenCore::from(Core::open_with(profile.path(), Arc::new(Talks(Arc::default()))).unwrap());
    let core = opened.share();
    choose_a_project(&core, folder.path());
    core.set_answers_on(true).unwrap();
    let answerer = Arc::new(Forgets::default());
    let asked = || answerer.asked.load(Ordering::Relaxed);
    let mut app = app(opened);
    app.state.answering = Answering::new(Some(Arc::clone(&answerer) as _));
    let talks = |state: &State| {
        let words = state.transcript.as_ref();
        state.meeting.phase == Phase::Recording && words.is_some_and(|it| !it.segments.is_empty())
    };
    core.start_meeting(crate::sample::setup());
    until(&core, talks);
    app.update(Ui::refresh);
    let view = |ui: &Ui| ui.answering.card(Instant::now()).view;
    let captions = app
        .state
        .captioner
        .view(Presentation::Visible, Instant::now());
    let sentence = captions.0.sentences[0].id;
    let first = core.state().meeting.generation;

    core.set_answers_on(false).unwrap();
    app.update(|ui, _| ui.find_answer(sentence));
    assert_eq!((asked(), view(&app.state)), (0, AnswerView::Closed));

    core.set_answers_on(true).unwrap();
    app.update(|ui, _| ui.find_answer(sentence));
    assert_eq!(asked(), 1);
    assert!(matches!(view(&app.state), AnswerView::Looking { .. }));

    let forgotten = || answerer.times.load(Ordering::Relaxed);
    let before = forgotten();
    core.set_answers_on(false).unwrap();
    app.update(Ui::refresh);
    assert_eq!(forgotten(), before + 1, "the switch ends what runs");
    assert!(!app.state.answering.card(Instant::now()).is_possible);
    core.set_answers_on(true).unwrap();

    core.stop_meeting();
    until(&core, |state| state.meeting.outcome.is_some());
    core.start_meeting(crate::sample::setup());
    until(&core, |state| {
        state.meeting.phase == Phase::Recording && state.meeting.generation != first
    });
    app.update(|ui, _| ui.find_answer(sentence));
    assert_eq!(
        (asked(), view(&app.state)),
        (1, AnswerView::Closed),
        "a sentence of the meeting before is no question for this one"
    );
    assert_eq!(app.request_quit(QuitReason::User), QuitResponse::Quit);
}

#[test]
fn off_ends_the_search_at_the_click_and_holds_when_it_is_not_saved() {
    let (profile, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let core = recording_core(profile.path());
    choose_a_project(&core, folder.path());
    core.set_answers_on(true).unwrap();
    let answerer = Arc::new(Forgets::default());
    let asked = || answerer.asked.load(Ordering::Relaxed);
    let forgotten = || answerer.times.load(Ordering::Relaxed);
    let sentence = Caption {
        id: CaptionId {
            segment: SegmentId(1),
            sentence: 0,
        },
        joined: Vec::new(),
        english: "How many tries?".into(),
        vietnamese: Vietnamese::None,
    };
    let find = |ui: &mut Ui| {
        let state = ui.state.clone().unwrap();
        ui.answering.find(&sentence, &state, Instant::now());
    };
    let offers = |ui: &Ui| ui.answering.card(Instant::now()).is_possible;
    let mut app = app(core);
    app.state.answering = Answering::new(Some(Arc::clone(&answerer) as _));
    app.update(Ui::refresh);
    app.state.app = None;
    app.update(|ui, _| find(ui));
    assert_eq!(asked(), 1);

    let before = forgotten();
    app.update(|ui, _| {
        ui.turn_answers(false);
        assert_eq!(forgotten(), before + 1, "the save has not even begun");
        assert!(!offers(ui));
    });
    app.update(Ui::refresh);
    app.update(|ui, tx| ui.saved(Request::AnswersOn, true, tx));
    app.update(|ui, _| find(ui));
    assert!(!offers(&app.state), "the store still has it on");
    assert_eq!(asked(), 1);

    app.update(|ui, _| ui.turn_answers(true));
    assert!(!offers(&app.state), "on counts only after it is saved");
    app.update(|ui, tx| ui.saved(Request::AnswersOn, false, tx));
    app.update(|ui, _| find(ui));
    assert!(offers(&app.state) && asked() == 2);
    assert_eq!(app.request_quit(QuitReason::User), QuitResponse::Quit);
}
