use std::env;
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use turnlilt_helper::{LONGEST_QUIT, Limit};

use crate::Surroundings;

const LOOK_FOR_SHORTER_LIMIT: Duration = Duration::from_millis(20);
const LOOK_FOR_END: Duration = Duration::from_millis(5);
const TIME_TO_END_BY_ITSELF: Duration = Duration::from_millis(500);
const TIME_TO_CLEAN_UP: Duration = Duration::from_millis(400);
const _: () = assert!(
    TIME_TO_CLEAN_UP.as_millis() < LONGEST_QUIT.as_millis() / 2,
    "a quit also has to delete files"
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Broken {
    OutOfTime,
    Failed,
}

pub(crate) struct Output {
    pub bytes: Vec<u8>,
    pub succeeded: bool,
}

pub(crate) fn with_only<'a>(
    command: &'a mut Command,
    surroundings: &Surroundings,
) -> &'a mut Command {
    let path = env::join_paths(&surroundings.programs).unwrap_or_default();
    command
        .env_clear()
        .env("HOME", &surroundings.home)
        .env("USER", &surroundings.user)
        .env("LANG", &surroundings.language)
        .env("TMPDIR", &surroundings.temporary)
        .env("PATH", path)
}

pub(crate) fn run(
    command: &mut Command,
    input: String,
    limit: &Limit,
    may_write: impl FnOnce() -> bool,
) -> Result<Output, Broken> {
    if limit.left().is_zero() {
        return Err(Broken::OutOfTime);
    }
    let failed = |_| Broken::Failed;
    let child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(failed)?;
    let mut group = Group(child);
    let mut stdin = group.0.stdin.take().expect("piped above");
    let mut stdout = group.0.stdout.take().expect("piped above");
    if !may_write() {
        return Err(Broken::OutOfTime);
    }
    thread::Builder::new()
        .name("turnlilt-answer-input".into())
        .spawn(move || {
            let _ = stdin.write_all(input.as_bytes());
        })
        .map_err(failed)?;
    let (done, finished) = mpsc::channel();
    thread::Builder::new()
        .name("turnlilt-answer-output".into())
        .spawn(move || {
            let mut bytes = Vec::new();
            let read = stdout.read_to_end(&mut bytes);
            let _ = done.send(read.map(|_| bytes));
        })
        .map_err(failed)?;
    let bytes = loop {
        let left = limit.left();
        if left.is_zero() {
            return Err(Broken::OutOfTime);
        }
        match finished.recv_timeout(left.min(LOOK_FOR_SHORTER_LIMIT)) {
            Ok(read) => break read.map_err(failed)?,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err(Broken::Failed),
        }
    };
    let status = group.ends_within(limit.left().min(TIME_TO_END_BY_ITSELF));
    Ok(Output {
        bytes,
        succeeded: status.is_some_and(|it| it.success()),
    })
}

struct Group(Child);

impl Group {
    fn ends_within(&mut self, time: Duration) -> Option<ExitStatus> {
        let end = Instant::now() + time;
        loop {
            if let Ok(Some(status)) = self.0.try_wait() {
                return Some(status);
            }
            if Instant::now() >= end {
                return None;
            }
            thread::sleep(LOOK_FOR_END);
        }
    }

    fn signal(&self, name: &str) {
        let _ = Command::new("/bin/kill")
            .args([name, "--", &format!("-{}", self.0.id())])
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        if self.ends_within(Duration::ZERO).is_none() {
            self.signal("-TERM");
            self.ends_within(TIME_TO_CLEAN_UP);
        }
        self.signal("-KILL");
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
