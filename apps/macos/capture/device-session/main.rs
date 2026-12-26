//! A session with the real system-audio path, for the owner of the Mac. `run.sh` starts it as
//! Turnlilt. It records only the tone of its own helper process and keeps levels and counts.
//!
//! `run.sh` shows the file `out` in the terminal and adds what the owner types to the file `in`,
//! because an app that LaunchServices starts has no terminal.

#[cfg(target_os = "macos")]
mod session;

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    session::main()
}

#[cfg(not(target_os = "macos"))]
fn main() {}
