#![cfg(unix)]
//! Answers from a project: [`AnswerWorker`] implements [`turnlilt_core::answers::Answerer`] with
//! the Claude Code that is installed on this Mac. The rules are in `docs/architecture/disclosure.md`.
//!
//! One request finds facts in a temporary copy of the project, with tools that only read. Another
//! one without tools says them in a style. Plain code checks both.
//!
//! The example `ask_project` asks real questions. It sends text to Claude.

mod audit;
mod claude;
mod copy;
mod facts;
mod folder;
mod keys;
mod process;
mod words;
mod worker;

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub use worker::AnswerWorker;

/// The program of Claude Code on this Mac, or `None` if it is not installed. It only looks for the
/// file. [`Surroundings::of_this_mac`] makes the worker use the same one.
pub fn find_claude_code() -> Option<PathBuf> {
    claude::program_in(&places(env::home_dir().as_deref()))
}

fn places(home: Option<&Path>) -> Vec<PathBuf> {
    let own = home.map(|it| it.join(".local/bin"));
    let usual = ["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from);
    let path = env::var_os("PATH").unwrap_or_default();
    let of_macos = ["/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(PathBuf::from);
    let mut places = Vec::new();
    let all = own.into_iter().chain(usual);
    for place in all.chain(env::split_paths(&path)).chain(of_macos) {
        if place.is_absolute() && !places.contains(&place) {
            places.push(place);
        }
    }
    places
}

/// What the programs get to know of this Mac. They see no other variable of the app.
#[derive(Clone)]
pub struct Surroundings {
    /// Claude Code keeps its login and its files below it.
    pub home: PathBuf,
    pub user: OsString,
    pub language: OsString,
    pub temporary: PathBuf,
    /// Where `claude` and `git` are looked for, in this order.
    pub programs: Vec<PathBuf>,
    /// The longest time for the facts, with the copy of the project.
    pub finding: Duration,
    /// The longest time for the words, with a second try.
    pub wording: Duration,
}

impl Surroundings {
    /// `None` if the user has no home folder.
    pub fn of_this_mac() -> Option<Self> {
        let home = env::home_dir().filter(|it| it.is_absolute())?;
        let programs = places(Some(&home));
        Some(Self {
            home,
            user: env::var_os("USER").unwrap_or_default(),
            language: env::var_os("LANG").unwrap_or_else(|| "en_US.UTF-8".into()),
            temporary: env::temp_dir(),
            programs,
            finding: Duration::from_secs(90),
            wording: Duration::from_secs(30),
        })
    }
}
