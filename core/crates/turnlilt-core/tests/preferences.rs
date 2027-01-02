use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use tempfile::TempDir;
use turnlilt_core::answers::SpeakingStyle;
use turnlilt_core::notes::{PROJECT_NAME, Project, ProjectId};
use turnlilt_core::{
    ANSWER_INSTRUCTION, CaptionStyle, Core, DATABASE_FILE, Display, ErrorCode, KeepAudio, Opacity,
    PanelEvent, Preferences, Presentation, Rect, Shortcut, Subscription, TextSize,
};

const WAIT: Duration = Duration::from_secs(5);

const OTHER: Shortcut = Shortcut {
    key: 'J',
    ..Shortcut::DEFAULT
};

fn state(hide_shortcut: Option<Shortcut>, revision: u64) -> Preferences {
    Preferences {
        placement: Default::default(),
        hide_shortcut,
        keep_audio: KeepAudio::Off,
        captions: CaptionStyle::default(),
        answers: Default::default(),
        revision,
    }
}

fn display(id: &str, x: f64) -> Display {
    Display {
        id: id.into(),
        visible: Rect {
            x,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        },
        mirrors: None,
        has_camera: false,
        is_current: false,
    }
}

fn at(x: f64, y: f64) -> Rect {
    Rect {
        x,
        y,
        width: 440.0,
        height: 200.0,
    }
}

fn database(profile: &TempDir) -> rusqlite::Connection {
    rusqlite::Connection::open(profile.path().join(DATABASE_FILE)).unwrap()
}

#[test]
fn empty_store_has_defaults_and_persists_explicit_values() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    assert_eq!(
        core.preferences().unwrap(),
        state(Some(Shortcut::DEFAULT), 0)
    );
    assert_eq!(
        core.set_hide_shortcut(Some(OTHER)).unwrap(),
        state(Some(OTHER), 1)
    );
    assert_eq!(core.state().preferences, state(Some(OTHER), 1));
    drop(core);

    let core = Core::open(profile.path()).unwrap();
    assert_eq!(core.preferences().unwrap(), state(Some(OTHER), 1));
    assert_eq!(
        core.set_hide_shortcut(Some(OTHER)).unwrap(),
        state(Some(OTHER), 1),
        "repeating the stored value changes nothing"
    );
}

#[test]
fn failed_write_reports_code_and_keeps_state() {
    let profile = TempDir::new().unwrap();
    drop(Core::open(profile.path()).unwrap());
    database(&profile)
        .execute_batch(
            "CREATE TRIGGER fail_writes BEFORE UPDATE ON preferences
             BEGIN SELECT RAISE(ABORT, 'injected'); END;",
        )
        .unwrap();

    let core = Core::open(profile.path()).unwrap();
    let error = core.set_hide_shortcut(Some(OTHER)).unwrap_err();
    assert_eq!(error.code(), ErrorCode::StoreWriteFailed);
    assert_eq!(error.code().as_str(), "store.write_failed");
    let unchanged = state(Some(Shortcut::DEFAULT), 0);
    assert_eq!(core.preferences().unwrap(), unchanged);
    assert_eq!(core.state().preferences, unchanged, "nothing is published");
}

#[test]
fn one_core_owns_a_profile() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    let error = Core::open(profile.path()).err().unwrap();
    assert_eq!(error.code(), ErrorCode::StoreInUse);
    drop(core);
    assert!(Core::open(profile.path()).is_ok());
}

#[test]
fn newer_schema_is_refused_without_fallback() {
    let profile = TempDir::new().unwrap();
    drop(Core::open(profile.path()).unwrap());
    database(&profile)
        .execute_batch("PRAGMA user_version = 99;")
        .unwrap();
    let error = Core::open(profile.path()).err().unwrap();
    assert_eq!(error.code(), ErrorCode::StoreIncompatible);
}

#[test]
fn unusable_profile_location_fails_to_open() {
    let parent = TempDir::new().unwrap();
    let file = parent.path().join("not-a-directory");
    std::fs::write(&file, b"").unwrap();
    let error = Core::open(&file).err().unwrap();
    assert_eq!(error.code(), ErrorCode::StoreUnavailable);
}

#[test]
fn closing_one_observer_keeps_the_other() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    let (first, first_wakes) = mpsc::channel();
    let (second, second_wakes) = mpsc::channel();
    let first_subscription = core.on_change(move || first.send(()).unwrap_or_default());
    let _second_subscription = core.on_change(move || second.send(()).unwrap_or_default());

    core.set_hide_shortcut(Some(OTHER)).unwrap();
    first_wakes.recv_timeout(WAIT).unwrap();
    second_wakes.recv_timeout(WAIT).unwrap();

    drop(first_subscription);
    first_wakes.try_iter().for_each(drop);
    second_wakes.try_iter().for_each(drop);
    core.set_hide_shortcut(None).unwrap();
    second_wakes.recv_timeout(WAIT).unwrap();
    drop(core);
    assert!(first_wakes.try_recv().is_err());
}

#[test]
fn cancel_waits_for_an_in_flight_callback_and_stops_later_ones() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    let (entered_tx, entered) = mpsc::channel();
    let (release, release_rx) = mpsc::channel::<()>();
    let release_rx = Mutex::new(release_rx);
    let calls = Arc::new(AtomicU32::new(0));
    let subscription = core.on_change({
        let calls = Arc::clone(&calls);
        move || {
            calls.fetch_add(1, Ordering::Relaxed);
            let _ = entered_tx.send(());
            let _ = release_rx.lock().unwrap().recv_timeout(WAIT);
        }
    });

    core.set_hide_shortcut(Some(OTHER)).unwrap();
    entered.recv_timeout(WAIT).unwrap();
    let (returned_tx, returned) = mpsc::channel();
    let canceller = std::thread::spawn(move || {
        subscription.cancel();
        returned_tx.send(()).unwrap();
    });
    assert_eq!(
        returned.recv_timeout(Duration::from_millis(200)),
        Err(RecvTimeoutError::Timeout),
        "cancel must not return while the callback runs"
    );
    release.send(()).unwrap();
    returned.recv_timeout(WAIT).unwrap();
    canceller.join().unwrap();

    core.set_hide_shortcut(None).unwrap();
    drop(core);
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[test]
fn a_change_while_a_callback_runs_wakes_again() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    let (entered, entries) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let released = Mutex::new(released);
    let _subscription = core.on_change(move || {
        let _ = entered.send(());
        let _ = released.lock().unwrap().recv_timeout(WAIT);
    });
    core.set_hide_shortcut(Some(OTHER)).unwrap();
    entries.recv_timeout(WAIT).unwrap();
    core.set_hide_shortcut(None).unwrap();
    core.set_hide_shortcut(Some(OTHER)).unwrap();
    release.send(()).unwrap();
    entries.recv_timeout(WAIT).expect("the later changes");
    release.send(()).unwrap();
    drop(core);
    assert!(entries.try_recv().is_err(), "at most one wake waits");
}

#[test]
fn a_change_right_before_the_core_goes_still_reaches_the_client() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    let (told, wakes) = mpsc::channel();
    let _subscription = core.on_change(move || {
        #[expect(
            clippy::disallowed_methods,
            reason = "the client is still busy when the core goes"
        )]
        std::thread::sleep(Duration::from_millis(50));
        let _ = told.send(());
    });
    core.set_hide_shortcut(Some(OTHER)).unwrap();
    drop(core);
    assert!(wakes.try_recv().is_ok());
}

#[test]
fn an_observer_may_own_another_subscription() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    let owned = core.on_change(|| {});
    let owner = core.on_change(move || {
        let _ = &owned;
    });
    let (returned, returns) = mpsc::channel();
    std::thread::spawn(move || {
        drop(owner);
        let _ = returned.send(());
    });
    returns.recv_timeout(WAIT).expect("no deadlock");
}

#[test]
fn callback_may_cancel_its_own_subscription_without_deadlock() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    let own = Arc::new(OnceLock::<Subscription>::new());
    let (cancelled, cancels) = mpsc::channel();
    let _ = own.set(core.on_change({
        let own = Arc::clone(&own);
        move || {
            let own_once_it_is_known = own.get();
            if let Some(subscription) = own_once_it_is_known {
                subscription.cancel();
                let _ = cancelled.send(());
            }
        }
    }));
    core.set_hide_shortcut(Some(OTHER)).unwrap();
    cancels.recv_timeout(WAIT).unwrap();
    core.set_hide_shortcut(None).unwrap();
    drop(core);
    assert!(cancels.try_recv().is_err());
}

#[test]
fn unusable_shortcuts_are_rejected() {
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    let plain = Shortcut {
        control: false,
        command: false,
        ..OTHER
    };
    let lowercase = Shortcut { key: 'h', ..OTHER };
    let separator = Shortcut { key: '+', ..OTHER };
    for shortcut in [plain, lowercase, separator] {
        let error = core.set_hide_shortcut(Some(shortcut)).unwrap_err();
        assert_eq!(error.code(), ErrorCode::RequestInvalid);
    }
    assert_eq!(core.preferences().unwrap().revision, 0);
}

#[test]
fn every_modifier_survives_a_reopen() {
    let profile = TempDir::new().unwrap();
    let all = Shortcut {
        key: '7',
        control: true,
        alt: true,
        shift: true,
        command: true,
    };
    let one = Shortcut {
        alt: false,
        shift: false,
        command: false,
        ..all
    };
    for shortcut in [Some(all), Some(one), None] {
        let core = Core::open(profile.path()).unwrap();
        core.set_hide_shortcut(shortcut).unwrap();
        drop(core);
        let core = Core::open(profile.path()).unwrap();
        assert_eq!(core.preferences().unwrap().hide_shortcut, shortcut);
    }
}

#[test]
fn the_look_of_the_captions_survives_a_reopen() {
    let profile = TempDir::new().unwrap();
    let default = CaptionStyle {
        size: TextSize::M,
        opacity: Opacity::Full,
        vietnamese: true,
        hides_while_shared: true,
    };
    assert_eq!(CaptionStyle::default(), default);
    let sizes = [TextSize::S, TextSize::L, TextSize::XL, TextSize::M];
    let opacities = [Opacity::Percent90, Opacity::Percent80, Opacity::Full];
    for (index, size) in sizes.into_iter().enumerate() {
        let captions = CaptionStyle {
            size,
            opacity: opacities[index % 3],
            vietnamese: index % 2 == 1,
            hides_while_shared: index % 2 == 0,
        };
        let core = Core::open(profile.path()).unwrap();
        core.set_captions(captions).unwrap();
        drop(core);
        let core = Core::open(profile.path()).unwrap();
        assert_eq!(core.preferences().unwrap().captions, captions);
    }
}

struct Projects {
    _folders: TempDir,
    profile: TempDir,
    paths: [std::path::PathBuf; 3],
    core: Core,
}

fn three_projects() -> Projects {
    let folders = TempDir::new().unwrap();
    let paths = ["parcel-tracker", "website", "billing"]
        .map(|name| folders.path().canonicalize().unwrap().join(name));
    let profile = TempDir::new().unwrap();
    let core = Core::open(profile.path()).unwrap();
    for path in &paths {
        std::fs::create_dir(path).unwrap();
        core.create_project_from(path).unwrap();
    }
    Projects {
        _folders: folders,
        profile,
        paths,
        core,
    }
}

fn names(projects: &[Project]) -> Vec<&str> {
    projects.iter().map(|it| it.name.as_str()).collect()
}

#[test]
fn projects_and_their_styles_survive_a_reopen() {
    let Projects {
        _folders,
        profile,
        paths,
        core,
    } = three_projects();
    let answers = core.preferences().unwrap().answers;
    assert_eq!(
        names(&answers.projects),
        ["parcel-tracker", "website", "billing"]
    );
    assert_eq!(answers.chosen, None, "only the user chooses");
    let [parcel, website, billing] = [0, 1, 2].map(|index| answers.projects[index].id);
    core.set_project_style(parcel, Some(SpeakingStyle::Professional))
        .unwrap();
    core.set_project_style(billing, Some(SpeakingStyle::Casual))
        .unwrap();
    core.set_project_style(billing, None).unwrap();
    assert!(!answers.is_on, "a project alone is no consent");
    assert!(core.set_answers_on(true).unwrap().answers.is_on);
    core.set_answer_style(SpeakingStyle::Casual).unwrap();
    core.set_answer_instruction("  Keep it short. ").unwrap();
    core.choose_project(Some(website)).unwrap();
    let saved = core.preferences().unwrap();
    assert_eq!(core.state().preferences, saved);
    assert_eq!(core.projects().unwrap(), saved.answers.projects);
    drop(core);

    let stored = Core::open(profile.path()).unwrap().preferences().unwrap();
    assert_eq!(stored, saved);
    let answers = stored.answers;
    let styles: Vec<_> = answers.projects.iter().map(|it| it.style).collect();
    assert_eq!(styles, [Some(SpeakingStyle::Professional), None, None]);
    let asked = answers.project_to_ask().unwrap();
    assert_eq!((&asked.code, asked.style), (&paths[1], answers.style));
    assert_eq!(answers.style, SpeakingStyle::Casual);
    assert!(answers.is_on);
    assert_eq!(answers.instruction.as_str(), "Keep it short.");
}

#[test]
fn a_code_folder_belongs_to_one_project_by_any_path() {
    let projects = three_projects();
    let core = &projects.core;
    let before = core.preferences().unwrap();
    let [parcel, website, _] = [0, 1, 2].map(|index| before.answers.projects[index].id);
    let first = &projects.paths[0];
    let link = projects.profile.path().join("link");
    std::os::unix::fs::symlink(first, &link).unwrap();
    for other_path in [first.join("../parcel-tracker/"), link.clone()] {
        let refused = core.create_project_from(&other_path).unwrap_err();
        assert_eq!(refused.code(), ErrorCode::CodeTaken);
        let refused = core.set_project_code(website, Some(&other_path));
        assert_eq!(refused.unwrap_err().code(), ErrorCode::CodeTaken);
    }
    assert_eq!(core.preferences().unwrap(), before);
    core.set_project_code(parcel, Some(&link)).unwrap();
    assert_eq!(core.projects().unwrap(), before.answers.projects, "its own");
    core.set_project_code(parcel, None).unwrap();
    core.set_project_code(website, Some(&link)).unwrap();
    let codes = core.projects().unwrap().into_iter().map(|it| it.code);
    let expected = [None, Some(first.clone()), Some(projects.paths[2].clone())];
    assert_eq!(codes.collect::<Vec<_>>(), expected);
}

#[test]
fn a_project_from_a_folder_gets_a_name_that_is_free() {
    let projects = three_projects();
    let core = &projects.core;
    let longest = "ổ".repeat(PROJECT_NAME);
    let shortened = format!("{} 2", "ổ".repeat(PROJECT_NAME - 2));
    for (place, folder, name) in [
        ("1", "Website", "Website 2"),
        ("2", "WEBSITE", "WEBSITE 3"),
        ("3", longest.as_str(), longest.as_str()),
        ("4", &format!("{longest}ổ"), &shortened),
        ("5", "a\nb", "a b"),
        ("6", " ", "Project"),
        ("7", "Thanh toa\u{301}n", "Thanh to\u{e1}n"),
        ("8", "THANH TO\u{c1}N", "THANH TO\u{c1}N 2"),
    ] {
        let path = projects.paths[0].join(place).join(folder);
        std::fs::create_dir_all(&path).unwrap();
        let id = core.create_project_from(&path).unwrap();
        let all = core.projects().unwrap();
        let last = all.last().unwrap();
        assert_eq!((last.id, last.name.as_str()), (id, name));
    }
    let taken = core.create_project("Thanh to\u{e1}n").unwrap_err();
    assert_eq!(taken.code(), ErrorCode::NameTaken);
}

#[test]
fn deleting_the_chosen_project_leaves_none_chosen() {
    let projects = three_projects();
    let core = &projects.core;
    let all = core.projects().unwrap();
    core.choose_project(Some(all[1].id)).unwrap();
    core.delete_project(all[0].id).unwrap();
    let answers = core.preferences().unwrap().answers;
    assert_eq!(names(&answers.projects), ["website", "billing"]);
    assert_eq!(answers.chosen, Some(all[1].id));
    core.delete_project(all[1].id).unwrap();
    let answers = core.preferences().unwrap().answers;
    assert_eq!(names(&answers.projects), ["billing"]);
    assert_eq!(answers.chosen, None);
    assert!(projects.paths.iter().all(|path| path.is_dir()));
}

#[test]
fn what_is_no_project_or_no_instruction_changes_nothing() {
    let projects = three_projects();
    let core = &projects.core;
    let before = core.preferences().unwrap();
    let file = projects.paths[0].join("file");
    std::fs::write(&file, b"").unwrap();
    for folder in [
        "website".as_ref(),
        "/".as_ref(),
        file.as_path(),
        &projects.paths[0].join("gone"),
    ] {
        let error = core.create_project_from(folder).unwrap_err();
        assert_eq!(error.code(), ErrorCode::RequestInvalid);
    }
    let gone = ProjectId([9; 16]);
    for result in [
        core.delete_project(gone),
        core.choose_project(Some(gone)),
        core.set_project_style(gone, Some(SpeakingStyle::Casual)),
        core.set_project_code(gone, None),
        core.set_project_code(gone, Some(projects.profile.path())),
    ] {
        assert_eq!(result.unwrap_err().code(), ErrorCode::NotFound);
    }
    let longest = "ạ".repeat(ANSWER_INSTRUCTION);
    for text in [&format!("{longest}a"), "two\nlines"] {
        let error = core.set_answer_instruction(text).unwrap_err();
        assert_eq!(error.code(), ErrorCode::RequestInvalid);
    }
    assert_eq!(core.preferences().unwrap(), before);
    core.set_answer_instruction(&longest).unwrap();
    let cleared = core.set_answer_instruction(" ").unwrap();
    assert_eq!(cleared.answers.instruction.as_str(), "");
}

#[test]
fn a_drag_is_saved_per_display_and_restored() {
    let profile = TempDir::new().unwrap();
    let both = [display("left", 0.0), display("right", 1920.0)];
    let core = Core::open(profile.path()).unwrap();
    core.panel_frame(&both, 440.0, 200.0).unwrap();
    let automatic = core.save_panel_placement().unwrap();
    assert_eq!(automatic, state(Some(Shortcut::DEFAULT), 0));
    for (frame, revision) in [(at(100.0, 200.0), 1), (at(2500.0, 600.0), 2)] {
        assert!(core.panel_moved(&both, frame));
        for _ in 0..2 {
            assert_eq!(core.save_panel_placement().unwrap().revision, revision);
        }
    }
    drop(core);

    let core = Core::open(profile.path()).unwrap();
    let restored = core.panel_frame(&both, 440.0, 200.0);
    assert_eq!(restored, Some(at(2500.0, 600.0)));
    let fallback = core.panel_frame(&both[..1], 440.0, 200.0);
    assert_eq!(fallback, Some(at(100.0, 200.0)));
    assert_eq!(core.save_panel_placement().unwrap().revision, 2);
}

#[test]
fn failed_position_save_stores_nothing_and_can_be_repeated() {
    let profile = TempDir::new().unwrap();
    drop(Core::open(profile.path()).unwrap());
    database(&profile)
        .execute_batch(
            "CREATE TRIGGER fail_writes BEFORE UPDATE ON preferences
             WHEN EXISTS (SELECT 1 FROM panel_bounds WHERE top > 0.3)
             BEGIN SELECT RAISE(ABORT, 'injected'); END;",
        )
        .unwrap();
    let displays = [display("only", 0.0)];
    let core = Core::open(profile.path()).unwrap();
    let low = at(300.0, 400.0);
    assert!(core.panel_moved(&displays, low));
    let error = core.save_panel_placement().unwrap_err();
    assert_eq!(error.code(), ErrorCode::StoreWriteFailed);
    let stored = core.preferences().unwrap();
    assert_eq!(
        stored,
        state(Some(Shortcut::DEFAULT), 0),
        "the bounds were written before the failure"
    );
    let kept = core.panel_frame(&displays, 440.0, 200.0);
    assert_eq!(kept, Some(low), "the panel stays where it was dropped");
    assert!(core.panel_moved(&displays, at(300.0, 100.0)));
    assert_eq!(core.save_panel_placement().unwrap().revision, 1);
}

#[test]
fn a_sharing_exception_is_never_stored() {
    let profile = TempDir::new().unwrap();
    let meeting = || "a".to_owned();
    let share = || PanelEvent::SharingStarted { share: "s".into() };
    let core = Core::open(profile.path()).unwrap();
    core.panel_event(PanelEvent::MeetingStarted { meeting: meeting() });
    core.panel_event(share());
    let warning = core.panel_event(PanelEvent::Show).warning.unwrap();
    let confirmed = core.panel_event(PanelEvent::ConfirmShow { warning });
    assert_eq!(confirmed.presentation, Presentation::Visible);
    assert_eq!(core.preferences().unwrap().revision, 0);
    drop(core);

    let core = Core::open(profile.path()).unwrap();
    core.panel_event(PanelEvent::MeetingStarted { meeting: meeting() });
    let state = core.panel_event(share());
    assert_eq!(state.presentation, Presentation::HiddenForSharing);
}

#[test]
fn unplugging_while_hidden_reveals_nothing() {
    let profile = TempDir::new().unwrap();
    let both = [display("left", 0.0), display("right", 1920.0)];
    let core = Core::open(profile.path()).unwrap();
    core.panel_event(PanelEvent::MeetingStarted {
        meeting: "a".into(),
    });
    assert!(core.panel_moved(&both, at(2500.0, 600.0)));
    let hidden = core.panel_event(PanelEvent::Hide);
    let fallback = core.panel_frame(&both[..1], 440.0, 200.0).unwrap();
    assert!(fallback.x + fallback.width <= 1920.0);
    let state_without_a_change = core.panel_event(PanelEvent::Hide);
    assert_eq!(state_without_a_change, hidden);
    let returned = core.panel_frame(&both, 440.0, 200.0);
    assert_eq!(returned, Some(at(2500.0, 600.0)));
    let shown = core.panel_event(PanelEvent::Show);
    assert_eq!(shown.presentation, Presentation::Visible);
}
