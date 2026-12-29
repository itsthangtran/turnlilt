//! The client of the helper process, against helpers that crash, hang or cannot start.
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use turnlilt_core::speech::Speech;
use turnlilt_speech::{
    Deadline, Engine, EngineProcess, Failure, Limit, SpeechWorker, Words, protocol,
};

/// A helper made of shell commands. `ready` says that it has loaded, and `ok` answers one detector
/// frame with silence.
///
/// The shell reads the script. Linux does not start a file that is still open for writing, and a
/// process that another test starts at that moment can hold it open.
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
    // Cargo sets this one for every test.
    assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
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
    // The same process, without loading again.
    assert_eq!(engine.detect(0, false, &silence, &soon()), Ok(vec![0.0]));
}

#[test]
fn a_call_ends_at_its_limit_even_if_the_helper_reads_nothing() {
    let mut engine = loaded(helper("hang", "ready; ok; exec sleep 60"));
    assert_eq!(engine.detect(0, true, &[0.0; 512], &soon()), Ok(vec![0.0]));
    // More than a pipe holds, so that writing blocks as well.
    let audio = vec![0.0; 320_000];
    let began = Instant::now();
    let result = engine.transcribe(&audio, None, &limit(0.3));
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
