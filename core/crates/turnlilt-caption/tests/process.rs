#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::thread;
use std::time::{Duration, Instant};
use std::{env, fs};

use turnlilt_caption::{
    CAPTION_MODEL, CaptionWorker, Deadline, Engine, EngineProcess, Failure, Limit,
};
use turnlilt_core::caption::{Translate, Unavailable};

fn helper(name: &str, script: &str) -> EngineProcess {
    EngineProcess::new("/bin/sh".into(), write_model(name, script))
}

fn write_model(name: &str, script: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let ready = r"ready() { printf '\001\000\000\000\000'; }";
    let ask = r"ask() { head -c 10 >/dev/null; }";
    let ok = r"ok() { ask; printf '\001\002\000\000\000vi'; }";
    let script = format!("{ready}\n{ask}\n{ok}\n{script}\n");
    fs::write(folder.join(CAPTION_MODEL), script).unwrap();
    folder
}

fn limit(seconds: f64) -> Limit {
    let latest = Instant::now() + Duration::from_secs_f64(seconds);
    Limit::new(latest, Deadline::default())
}

fn loaded(mut engine: EngineProcess) -> EngineProcess {
    assert_eq!(engine.load(&limit(5.0)), Ok(()));
    engine
}

fn ask(engine: &mut EngineProcess) -> Result<String, Failure> {
    let answer = engine.answer("s", "u", &limit(5.0), &mut |_| {})?;
    Ok(answer.as_str().to_owned())
}

#[test]
fn a_helper_answers_and_sees_no_variable_of_the_app() {
    let set_by_cargo = env::var_os("CARGO_MANIFEST_DIR");
    assert!(set_by_cargo.is_some());
    let script = r#"[ -z "${CARGO_MANIFEST_DIR+set}" ] || exit 1; ready; ok; ok"#;
    let mut engine = loaded(helper("environment", script));
    assert_eq!(ask(&mut engine).as_deref(), Ok("vi"));
    assert_eq!(ask(&mut engine).as_deref(), Ok("vi"));
}

#[test]
fn a_crashed_helper_is_lost_until_it_is_loaded_again() {
    let mut engine = loaded(helper("crash", "ready; ok; ask; kill -KILL $$"));
    assert_eq!(ask(&mut engine).as_deref(), Ok("vi"));
    assert_eq!(ask(&mut engine), Err(Failure::Lost));
    assert_eq!(ask(&mut engine), Err(Failure::Lost));
    assert_eq!(engine.load(&limit(5.0)), Ok(()));
    assert_eq!(ask(&mut engine).as_deref(), Ok("vi"));
}

#[test]
fn a_helper_that_refuses_a_text_goes_on() {
    let refuse = r"ask; printf '\000\000\000\000\000'";
    let mut engine = loaded(helper("refuse", &format!("ready; {refuse}; ok")));
    assert_eq!(ask(&mut engine), Err(Failure::Refused));
    assert_eq!(ask(&mut engine).as_deref(), Ok("vi"));
}

#[test]
fn a_call_ends_at_its_limit_even_if_the_helper_reads_nothing() {
    let mut engine = loaded(helper("hang", "ready; exec sleep 60"));
    let more_than_a_pipe_holds = "u".repeat(1 << 20);
    let began = Instant::now();
    let result = engine.answer("s", &more_than_a_pipe_holds, &limit(0.3), &mut |_| {});
    assert_eq!(result, Err(Failure::Lost));
    let took = began.elapsed();
    assert!(
        took >= Duration::from_millis(300) && took < Duration::from_secs(3),
        "{took:?}"
    );
}

#[test]
fn a_limit_that_is_shortened_ends_a_running_call() {
    let mut engine = loaded(helper("shortened", "ready; exec sleep 60"));
    let deadline = Deadline::default();
    let limit = Limit::new(Instant::now() + Duration::from_secs(30), deadline.clone());
    let began = Instant::now();
    let release = thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        deadline.set(Instant::now());
    });
    assert_eq!(
        engine.answer("s", "u", &limit, &mut |_| {}),
        Err(Failure::Lost)
    );
    assert!(
        began.elapsed() < Duration::from_secs(3),
        "{:?}",
        began.elapsed()
    );
    release.join().unwrap();
}

#[test]
fn what_is_not_an_answer_ends_the_helper() {
    let huge = r"ask; printf '\001\377\377\377\377'; exec sleep 60";
    let mut engine = loaded(helper("garbage", &format!("ready; {huge}")));
    assert_eq!(ask(&mut engine), Err(Failure::Lost));
}

#[test]
fn a_missing_model_is_told_apart_from_a_program_that_does_not_load() {
    let none = Path::new("/nonexistent");
    let mut engine = EngineProcess::new("/bin/sh".into(), none.into());
    assert_eq!(engine.load(&limit(5.0)), Err(Unavailable::NoModel));

    let damaged = helper("damaged", "exit 1").load(&limit(5.0));
    assert_eq!(damaged, Err(Unavailable::NotWorking));

    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("damaged");
    let mut engine = EngineProcess::new(PathBuf::from("/nonexistent/helper"), folder);
    assert_eq!(engine.load(&limit(5.0)), Err(Unavailable::NotWorking));
    assert_eq!(ask(&mut engine), Err(Failure::Lost));
}

#[test]
fn no_helper_outlives_an_app_that_quits_during_the_load() {
    const APP: &str = "TURNLILT_TEST_APP_THAT_QUITS";
    if let Some(folder) = env::var_os(APP) {
        let folder = PathBuf::from(folder);
        let loads = folder.join("loads");
        let worker = CaptionWorker::new(EngineProcess::new("/bin/sh".into(), folder)).unwrap();
        worker.prepare(Box::new(|_| {}));
        let end = Instant::now() + Duration::from_secs(20);
        while !loads.exists() {
            assert!(Instant::now() < end, "the helper never began to load");
            thread::sleep(Duration::from_millis(1));
        }
        drop(worker);
        process::exit(0);
    }
    let loading = r#"cd "${0%/*}"; echo $$ > pid; mv pid loads; exec sleep 60"#;
    let folder = write_model("quit", loading);
    let app = Command::new(env::current_exe().unwrap())
        .arg("no_helper_outlives_an_app_that_quits_during_the_load")
        .env(APP, &folder)
        .output()
        .unwrap();
    assert!(app.status.success(), "{app:?}");
    let helper = fs::read_to_string(folder.join("loads")).unwrap();
    let end_if_left = Command::new("kill").args(["-KILL", helper.trim()]).output();
    let was_left = end_if_left.unwrap().status.success();
    assert!(!was_left, "the helper still ran");
}

#[test]
fn a_load_ends_at_its_limit() {
    let mut engine = helper("load", "exec sleep 60");
    let began = Instant::now();
    assert_eq!(engine.load(&limit(0.3)), Err(Unavailable::NotWorking));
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
        "[ /dev/fd/2 -ef /dev/null ] || exit 1; ready",
    ));
}

const PARTS_THAT_CUT_A_LETTER_IN_HALF: &str =
    r"printf '\002\001\000\000\000\304\002\004\000\000\000\220\303\243 '";

fn ask_with_parts(
    engine: &mut EngineProcess,
    seconds: f64,
) -> (Result<String, Failure>, Vec<String>) {
    let mut seen = Vec::new();
    let answer = engine.answer("s", "u", &limit(seconds), &mut |so_far| {
        seen.push(so_far.to_owned());
    });
    (answer.map(|text| text.as_str().to_owned()), seen)
}

#[test]
fn an_answer_is_seen_while_it_is_written() {
    let script = format!(
        r"ready; ask; {PARTS_THAT_CUT_A_LETTER_IN_HALF}; printf '\001\002\000\000\000vi'; ok"
    );
    let mut engine = loaded(helper("parts", &script));
    let (answer, seen) = ask_with_parts(&mut engine, 5.0);
    assert_eq!(answer.as_deref(), Ok("vi"));
    assert_eq!(seen, ["", "Đã "]);
    let seen_of_the_next_answer = ask_with_parts(&mut engine, 5.0).1;
    assert_eq!(seen_of_the_next_answer, Vec::<String>::new());
}

#[test]
fn parts_of_a_refused_answer_are_no_caption() {
    let refuse = r"printf '\000\000\000\000\000'";
    let mut engine = loaded(helper(
        "refused-parts",
        &format!("ready; ask; {PARTS_THAT_CUT_A_LETTER_IN_HALF}; {refuse}; ok"),
    ));
    let (answer, seen) = ask_with_parts(&mut engine, 5.0);
    assert_eq!(answer, Err(Failure::Refused));
    assert_eq!(seen.len(), 2);
    assert_eq!(ask(&mut engine).as_deref(), Ok("vi"));
}

#[test]
fn a_helper_that_dies_or_hangs_in_the_middle_of_an_answer_is_lost() {
    for (name, end) in [("dies", "exit 1"), ("stops", "exec sleep 60")] {
        let mut engine = loaded(helper(
            name,
            &format!("ready; ask; {PARTS_THAT_CUT_A_LETTER_IN_HALF}; {end}"),
        ));
        let began = Instant::now();
        let (answer, seen) = ask_with_parts(&mut engine, 0.5);
        assert_eq!(answer, Err(Failure::Lost), "{name}");
        assert_eq!(seen.len(), 2, "{name}");
        assert!(began.elapsed() < Duration::from_secs(3), "{name}");
    }
}

#[test]
fn parts_without_end_are_not_an_answer() {
    let endless_parts_of_64_kib =
        "ready; ask; while :; do printf '\\002\\000\\000\\001\\000'; head -c 65536 /dev/zero; done";
    let mut engine = loaded(helper("endless", endless_parts_of_64_kib));
    let began = Instant::now();
    assert_eq!(ask(&mut engine), Err(Failure::Lost));
    assert!(
        began.elapsed() < Duration::from_secs(4),
        "{:?}",
        began.elapsed()
    );
}
