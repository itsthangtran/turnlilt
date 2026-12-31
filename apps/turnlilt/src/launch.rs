//! What the command line asks for. An ordinary launch has no arguments.

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub const SAMPLE_ARGUMENT: &str = "--sample-meeting";
/// Without it only the user's own profile can record.
pub const REAL_ARGUMENT: &str = "--real-inputs";

const NOT_SEPARATE: &str = "--sample-meeting needs --profile with a separate directory";

/// What a meeting would record. Every launch says it, and nothing falls back to `Real`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    /// The microphone and the sound of this Mac.
    Real,
    /// The sample meeting, with made-up sound, words, translations and sharing signals.
    MadeUp,
    /// No meeting can start.
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchOptions {
    pub profile: PathBuf,
    pub sound: Sound,
}

impl LaunchOptions {
    pub fn is_sample(&self) -> bool {
        self.sound == Sound::MadeUp
    }

    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self, String> {
        let own = own_profile().ok_or("the home directory is unknown")?;
        Self::parse_with(arguments, own)
    }

    fn parse_with(
        arguments: impl IntoIterator<Item = OsString>,
        own: PathBuf,
    ) -> Result<Self, String> {
        let mut arguments = arguments.into_iter();
        let mut profile = None;
        let (mut sample_meeting, mut real_inputs) = (false, false);
        while let Some(argument) = arguments.next() {
            if argument == "--profile" {
                let path = arguments.next().map(PathBuf::from);
                profile = Some(
                    path.filter(|path| path.is_absolute())
                        .ok_or("--profile needs an absolute path")?,
                );
            } else if argument == SAMPLE_ARGUMENT {
                sample_meeting = true;
            } else if argument == REAL_ARGUMENT {
                real_inputs = true;
            } else if argument.to_string_lossy().starts_with("--") {
                return Err("unknown option".into());
            }
        }
        // Forced by macOS: most volumes ignore the case of a name.
        if sample_meeting
            && profile
                .as_ref()
                .is_none_or(|path| folded(path) == folded(&own))
        {
            return Err(NOT_SEPARATE.into());
        }
        let sound = match (sample_meeting, real_inputs) {
            (true, true) => return Err("choose --sample-meeting or --real-inputs".into()),
            (true, false) => Sound::MadeUp,
            (false, true) => Sound::Real,
            (false, false) if profile.is_some() => Sound::None,
            (false, false) => Sound::Real,
        };
        Ok(Self {
            profile: profile.unwrap_or(own),
            sound,
        })
    }

    /// Creates the profile of a sample meeting and compares files, not names, because two paths
    /// can lead to one folder.
    pub fn prepare(&self) -> Result<(), String> {
        match own_profile() {
            Some(own) if self.is_sample() => prepare_sample(&self.profile, &own),
            _ => Ok(()),
        }
    }
}

fn prepare_sample(profile: &Path, own: &Path) -> Result<(), String> {
    let is_new = !profile.exists();
    fs::create_dir_all(profile).map_err(|_| "the --profile directory could not be created")?;
    let same = |file: &str| {
        let theirs = volume_and_file_number(&own.join(file));
        theirs.is_some() && theirs == volume_and_file_number(&profile.join(file))
    };
    if same("") || same(turnlilt_core::DATABASE_FILE) {
        if is_new {
            remove_if_empty(profile);
        }
        return Err(NOT_SEPARATE.into());
    }
    Ok(())
}

fn remove_if_empty(folder: &Path) {
    let _ = fs::remove_dir(folder);
}

fn volume_and_file_number(path: &Path) -> Option<(u64, u64)> {
    fs::metadata(path).ok().map(|file| (file.dev(), file.ino()))
}

fn folded(path: &Path) -> String {
    let resolved = fs::canonicalize(path).unwrap_or_else(|_| path.components().collect());
    resolved.to_string_lossy().to_lowercase()
}

fn own_profile() -> Option<PathBuf> {
    let home = std::env::home_dir()?;
    Some(home.join("Library/Application Support/com.itsthangtran.turnlilt"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<LaunchOptions, String> {
        LaunchOptions::parse_with(arguments.iter().map(OsString::from), "/own".into())
    }

    #[test]
    fn a_sample_needs_its_own_profile() {
        let ordinary = parse(&[]).unwrap();
        assert_eq!(ordinary.profile, Path::new("/own"));
        assert_eq!(
            parse(&["--profile", "/a"]).unwrap().profile,
            Path::new("/a")
        );
        for refused in [
            &["--profile"][..],
            &["--profile", "relative"],
            &[SAMPLE_ARGUMENT],
            &[SAMPLE_ARGUMENT, "--profile", "/own"],
            &[SAMPLE_ARGUMENT, "--profile", "/OWN/"],
        ] {
            assert!(parse(refused).is_err(), "{refused:?}");
        }
    }

    #[test]
    fn another_profile_records_only_when_told_to() {
        let sound = |arguments: &[&str]| parse(arguments).map(|options| options.sound);
        assert_eq!(sound(&[]), Ok(Sound::Real), "the user opened the app");
        assert_eq!(sound(&["-NSDocument", "YES"]), Ok(Sound::Real));
        assert_eq!(sound(&["--profile", "/a"]), Ok(Sound::None));
        let sample = ["--profile", "/a", SAMPLE_ARGUMENT];
        assert_eq!(sound(&sample), Ok(Sound::MadeUp));
        assert_eq!(sound(&["--profile", "/a", REAL_ARGUMENT]), Ok(Sound::Real));
        for refused in [
            &["--profile", "/a", SAMPLE_ARGUMENT, REAL_ARGUMENT][..],
            &["--profile", "/a", "--sample-meetin"],
            &["--sample-meetin"],
            &["--profil", "/a"],
        ] {
            assert!(sound(refused).is_err(), "{refused:?}");
        }
    }

    #[test]
    fn a_sample_never_reaches_the_users_profile_through_another_name() {
        let folder = tempfile::tempdir().unwrap();
        let (own, link) = (folder.path().join("own"), folder.path().join("link"));
        fs::create_dir(&own).unwrap();
        std::os::unix::fs::symlink(&own, &link).unwrap();
        assert!(prepare_sample(&link, &own).is_err());
        assert!(own.exists());

        let store = turnlilt_core::DATABASE_FILE;
        let with_the_users_store = folder.path().join("other");
        fs::write(own.join(store), "x").unwrap();
        fs::create_dir(&with_the_users_store).unwrap();
        fs::hard_link(own.join(store), with_the_users_store.join(store)).unwrap();
        assert!(prepare_sample(&with_the_users_store, &own).is_err());

        remove_if_empty(&own);
        assert!(own.join(store).exists(), "a folder with a file stays");

        let separate = folder.path().join("separate");
        prepare_sample(&separate, &own).unwrap();
        assert!(separate.is_dir());
    }
}
