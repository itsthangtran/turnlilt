#![cfg(unix)]

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use std::{fs, io};

use turnlilt_helper::{Deadline, Helper, LONGEST_QUIT, Limit, WorkerThread};

// Forced by Linux: a file that is still open for writing cannot be started, so the shell reads it.
fn write_script(name: &str, script: &str) -> PathBuf {
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::write(&file, script).unwrap();
    file
}

fn soon() -> Limit {
    Limit::new(Instant::now() + Duration::from_secs(5), Deadline::default())
}

fn helper_that_never_reads(name: &str) -> (Helper, String) {
    let script = write_script(name, "echo $$; exec sleep 60");
    let helper = Helper::start(Path::new("/bin/sh"), &script).unwrap();
    let id = |_: &mut _, output: &mut io::BufReader<_>| {
        let mut id = String::new();
        output.read_line(&mut id)?;
        Ok(id.trim().to_owned())
    };
    helper.within(&soon(), id).unwrap()
}

fn runs(id: &str) -> bool {
    let found = Command::new("kill").args(["-0", id]).output().unwrap();
    found.status.success()
}

#[test]
fn a_dropped_helper_is_gone_at_once() {
    let (helper, id) = helper_that_never_reads("dropped");
    assert!(runs(&id));
    drop(helper);
    assert!(!runs(&id));
}

#[test]
fn a_failed_exchange_ends_the_helper() {
    let (helper, id) = helper_that_never_reads("failed");
    let failed = helper.within(&soon(), |_, _| {
        Err::<(), _>(io::ErrorKind::InvalidData.into())
    });
    assert!(failed.is_err());
    assert!(!runs(&id));
}

#[test]
fn a_limit_ends_a_write_that_the_helper_does_not_read() {
    let (helper, id) = helper_that_never_reads("limit");
    let deadline = Deadline::default();
    let limit = Limit::new(Instant::now() + Duration::from_secs(60), deadline.clone());
    deadline.set(Instant::now() + Duration::from_millis(200));
    let more_than_a_pipe_holds = vec![0; 1 << 20];
    let written = helper.within(&limit, |input, _| input.write_all(&more_than_a_pipe_holds));
    assert!(written.is_err());
    assert!(limit.left().is_zero());
    assert!(!runs(&id));
}

#[test]
fn dropping_a_worker_waits_until_its_engine_is_dropped() {
    let (helper, id) = helper_that_never_reads("worker");
    let (end, ended) = mpsc::channel::<()>();
    let thread = WorkerThread::start("test", move || {
        let _helper = helper;
        let _ = ended.recv();
    });
    drop(end);
    drop(thread.unwrap());
    assert!(!runs(&id));
}

#[test]
fn a_worker_that_does_not_end_holds_up_a_quit_only_until_the_limit() {
    let (_end, ended) = mpsc::channel::<()>();
    let thread = WorkerThread::start("test", move || {
        let _ = ended.recv();
    });
    let began = Instant::now();
    drop(thread.unwrap());
    let took = began.elapsed();
    assert!(took >= LONGEST_QUIT && took < LONGEST_QUIT * 3, "{took:?}");
}
