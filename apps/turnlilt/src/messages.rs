//! Words for errors and shortcuts. The same error always gets the same words.

use turnlilt_core::{CoreError, Shortcut};

pub const UNEXPECTED: &str = "Turnlilt couldn’t complete this request.";
pub const SHORTCUT_NOT_SAVED: &str = "Couldn’t save the shortcut. Try again.";
pub const PLACEMENT_NOT_SAVED: &str =
    "Couldn’t save the panel position. Move the panel to try again.";

pub const CAPTIONS_NOT_SAVED: &str = "Couldn’t save how the captions look. Try again.";

pub const SETTING_NOT_SAVED: &str = "Couldn’t save this setting. Try again.";
pub const PROJECTS_NOT_SAVED: &str = "Couldn’t change the projects. Try again.";
pub const HIDDEN_FOR_SHARING: &str = "Captions are hidden while your screen is shared or recorded.";
pub const SHARING_UNKNOWN: &str =
    "This version of macOS doesn’t say when the screen is shared. Hide the captions yourself.";

/// Why the profile could not be opened or read.
pub fn profile_problem(error: &CoreError) -> &'static str {
    match error.code().as_str() {
        "store.in_use" => "Another copy of Turnlilt is using this profile.",
        "store.incompatible" => "This profile needs a newer version of Turnlilt.",
        "store.migration_failed" => "Couldn’t update this profile. Your data is unchanged.",
        "store.unavailable" => "Turnlilt couldn’t read this profile.",
        "store.not_writable" => "Turnlilt can’t write to this profile. Your data is unchanged.",
        _ => UNEXPECTED,
    }
}

pub fn shortcut_taken(shortcut: Shortcut) -> String {
    format!(
        "{} is used by macOS or another app. Choose another shortcut in Settings.",
        symbols(shortcut)
    )
}

/// As in a menu: ⌃⇧⌘H.
pub fn symbols(shortcut: Shortcut) -> String {
    let held = [
        (shortcut.control, '⌃'),
        (shortcut.alt, '⌥'),
        (shortcut.shift, '⇧'),
        (shortcut.command, '⌘'),
    ];
    held.iter()
        .filter(|(held, _)| *held)
        .map(|(_, symbol)| *symbol)
        .chain([shortcut.key])
        .collect()
}

/// Only a launch with `--profile` and nothing to record can show this.
pub const NO_INPUTS: &str =
    "This profile can’t record. Open Turnlilt with --real-inputs or --sample-meeting.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_reads_as_in_a_menu() {
        assert_eq!(symbols(Shortcut::DEFAULT), "⌃⇧⌘H");
        let shortcut = Shortcut {
            key: '7',
            control: false,
            alt: true,
            shift: false,
            command: true,
        };
        assert_eq!(symbols(shortcut), "⌥⌘7");
    }
}
