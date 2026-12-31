#![cfg(unix)]

#[cfg(target_os = "macos")]
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};
use std::{env, fs};

use turnlilt_core::speech::Speech;
use turnlilt_speech::{
    Deadline, Engine, EngineProcess, Failure, Limit, SpeechWorker, Words, protocol,
};

// Forced by Linux: a file that is still open for writing cannot be started, and a process that
// another test starts at that moment can hold it open. So the shell reads the script.
fn helper(name: &str, script: &str) -> EngineProcess {
    EngineProcess::new("/bin/sh".into(), write_script(name, script))
}

fn write_script(name: &str, script: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("helper");
    let ok = r"ok() { head -c $((9 + 512 * 4)) >/dev/null; printf '\001\004\000\000\000\000\000\000\000'; }";
    let ready = r"ready() { printf '\001\000\000\000\000'; }";
    fs::write(&file, format!("{ready}\n{ok}\n{script}\n")).unwrap();
    file
}

fn limit(seconds: f64) -> Limit {
    let latest = Instant::now() + Duration::from_secs_f64(seconds);
    Limit::new(latest, Deadline::default())
}

fn soon() -> Limit {
    limit(5.0)
}

fn loaded(mut engine: EngineProcess) -> EngineProcess {
    assert!(engine.load(&soon()), "not loaded");
    engine
}

#[test]
fn the_helper_sees_no_variable_of_the_app() {
    let set_by_cargo = env::var_os("CARGO_MANIFEST_DIR");
    assert!(set_by_cargo.is_some());
    let script = r#"[ -z "${CARGO_MANIFEST_DIR+set}" ] || exit 1; ready; ok"#;
    let mut engine = loaded(helper("environment", script));
    assert_eq!(engine.detect(0, true, &[0.0; 512], &soon()), Ok(vec![0.0]));
}

#[test]
fn a_crash_costs_one_call_and_the_next_one_gets_a_new_process() {
    let mut engine = loaded(helper("crash", "ready; ok; kill -ABRT $$"));
    let silence = [0.0; 512];
    assert_eq!(engine.detect(0, true, &silence, &soon()), Ok(vec![0.0]));
    assert_eq!(
        engine.detect(0, false, &silence, &soon()),
        Err(Failure::Lost)
    );
    assert!(engine.load(&soon()));
    assert_eq!(engine.detect(0, false, &silence, &soon()), Ok(vec![0.0]));
}

#[test]
fn a_helper_that_refuses_audio_goes_on() {
    let refuse = r"head -c $((9 + 512 * 4)) >/dev/null; printf '\000\000\000\000\000'";
    let mut engine = loaded(helper("refuse", &format!("ready; {refuse}; ok")));
    let silence = [0.0; 512];
    let refused = engine.detect(0, true, &silence, &soon());
    assert_eq!(refused, Err(Failure::Refused));
    let without_loading_again = engine.detect(0, false, &silence, &soon());
    assert_eq!(without_loading_again, Ok(vec![0.0]));
}

#[test]
fn a_call_ends_at_its_limit_even_if_the_helper_reads_nothing() {
    let mut engine = loaded(helper("hang", "ready; ok; exec sleep 60"));
    assert_eq!(engine.detect(0, true, &[0.0; 512], &soon()), Ok(vec![0.0]));
    let more_than_a_pipe_holds = vec![0.0; 320_000];
    let began = Instant::now();
    let result = engine.transcribe(&more_than_a_pipe_holds, None, &limit(0.3));
    assert!(matches!(result, Err(Failure::Lost)));
    let took = began.elapsed();
    assert!(
        took >= Duration::from_millis(300) && took < Duration::from_secs(3),
        "{took:?}"
    );
}

#[test]
fn a_missing_program_or_model_does_not_load() {
    let mut missing = EngineProcess::new("/nonexistent/helper".into(), PathBuf::new());
    assert!(!missing.load(&soon()));
    assert_eq!(
        missing.detect(0, true, &[0.0; 512], &soon()),
        Err(Failure::Lost)
    );
    let program = env!("CARGO_BIN_EXE_turnlilt-speech-engine").into();
    assert!(!EngineProcess::new(program, PathBuf::new()).load(&soon()));
}

#[test]
fn a_helper_killed_while_it_loads_is_started_again() {
    let once = r#"[ -e "$0.killed" ] || { : > "$0.killed"; kill -KILL $$; }; ready; ok"#;
    let script = write_script("killed", once);
    let killed = script.with_file_name("helper.killed");
    let worker = SpeechWorker::new(EngineProcess::new("/bin/sh".into(), script)).unwrap();
    let (answer, answered) = mpsc::channel();
    worker.prepare(Box::new(move |works| {
        let _ = answer.send(works);
    }));
    assert_eq!(answered.recv_timeout(Duration::from_secs(5)), Ok(true));
    assert!(killed.exists());
}

#[test]
fn no_helper_outlives_an_app_that_quits_during_the_load() {
    const APP: &str = "TURNLILT_TEST_APP_THAT_QUITS";
    if let Some(script) = env::var_os(APP) {
        let loads = Path::new(&script).with_file_name("helper.loads");
        let engine = EngineProcess::new("/bin/sh".into(), script.into());
        let worker = SpeechWorker::new(engine).unwrap();
        worker.prepare(Box::new(|_| {}));
        let end = Instant::now() + Duration::from_secs(20);
        while !loads.exists() {
            assert!(Instant::now() < end, "the helper never began to load");
            thread::sleep(Duration::from_millis(1));
        }
        drop(worker);
        process::exit(0);
    }
    let loading = r#"echo $$ > "$0.pid"; mv "$0.pid" "$0.loads"; exec sleep 60"#;
    let script = write_script("quit", loading);
    let app = Command::new(env::current_exe().unwrap())
        .arg("no_helper_outlives_an_app_that_quits_during_the_load")
        .env(APP, &script)
        .output()
        .unwrap();
    assert!(app.status.success(), "{app:?}");
    let helper = fs::read_to_string(script.with_file_name("helper.loads")).unwrap();
    let end_if_left = Command::new("kill").args(["-KILL", helper.trim()]).output();
    let was_left = end_if_left.unwrap().status.success();
    assert!(!was_left, "the helper still ran");
}

#[test]
#[cfg(target_os = "macos")]
fn the_engine_ends_with_the_app_while_it_loads() {
    engine_ends_with_the_app("app-dies", &[]);
}

#[test]
#[cfg(target_os = "macos")]
fn a_part_of_a_request_does_not_hide_the_end_of_the_app() {
    engine_ends_with_the_app("app-dies-in-a-request", &[1]);
}

#[cfg(target_os = "macos")]
fn engine_ends_with_the_app(name: &str, sent: &[u8]) {
    let models = write_script(name, "").with_file_name("");
    let never_opens = models.join(turnlilt_speech::VOICE_MODEL);
    let made = Command::new("mkfifo").arg(never_opens).status().unwrap();
    assert!(made.success());
    let mut engine = Command::new(env!("CARGO_BIN_EXE_turnlilt-speech-engine"))
        .arg(&models)
        .stdin(process::Stdio::piped())
        .stdout(process::Stdio::null())
        .spawn()
        .unwrap();
    let mut app = engine.stdin.take().unwrap();
    app.write_all(sent).unwrap();
    thread::sleep(Duration::from_millis(300));
    assert!(engine.try_wait().unwrap().is_none(), "it does not load");
    drop(app);
    let end = Instant::now() + Duration::from_secs(5);
    while engine.try_wait().unwrap().is_none() && Instant::now() < end {
        thread::sleep(Duration::from_millis(5));
    }
    let ended = engine.try_wait().unwrap();
    let _ = engine.kill();
    assert!(ended.is_some_and(|status| status.success()), "{ended:?}");
}

#[test]
fn a_load_ends_at_its_limit() {
    let mut engine = helper("load", "exec sleep 60");
    let began = Instant::now();
    assert!(!engine.load(&limit(0.3)));
    let took = began.elapsed();
    assert!(
        took >= Duration::from_millis(300) && took < Duration::from_secs(3),
        "{took:?}"
    );
}

#[test]
fn what_the_helper_prints_as_an_error_goes_nowhere() {
    loaded(helper(
        "errors",
        "[ /dev/fd/2 -ef /dev/null ] || exit 1; ready; ok",
    ));
}

#[test]
fn stop_shortens_a_call_that_already_runs() {
    let mut engine = loaded(helper("shorten", "ready; ok; exec sleep 60"));
    let silence = [0.0; 512];
    assert_eq!(engine.detect(0, true, &silence, &soon()), Ok(vec![0.0]));
    let deadline = Deadline::default();
    let limit = Limit::new(Instant::now() + Duration::from_secs(30), deadline.clone());
    let began = Instant::now();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        deadline.set(Instant::now() + Duration::from_millis(200));
    });
    let result = engine.detect(0, false, &silence, &limit);
    assert_eq!(result, Err(Failure::Lost));
    let took = began.elapsed();
    assert!(
        took >= Duration::from_millis(500) && took < Duration::from_secs(3),
        "{took:?}"
    );
}

#[test]
fn words_come_through_the_pipe_with_their_times() {
    for words in [
        Words {
            text: "Two words.\nThree – più".into(),
            language: Some("it".into()),
            times: vec![(0, 300), (310, 520), (600, 700), (700, 701), (900, 1200)],
        },
        Words {
            text: "No times".into(),
            language: None,
            times: Vec::new(),
        },
    ] {
        assert_eq!(protocol::read_words(&protocol::words(&words)), Some(words));
    }
    for broken in ["en", "en\n0-300", "en\n0-300 x\nTwo words", "en\n-5-3\nOne"] {
        assert_eq!(protocol::read_words(broken.as_bytes()), None, "{broken}");
    }
}
