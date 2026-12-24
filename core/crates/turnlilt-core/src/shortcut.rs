use std::fmt;
use std::str::FromStr;

/// A global shortcut in platform-neutral terms. The native host maps it to a physical key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    /// `A` to `Z` or `0` to `9`.
    pub key: char,
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    pub command: bool,
}

impl Shortcut {
    pub const DEFAULT: Self = Self {
        key: 'H',
        control: true,
        alt: false,
        shift: true,
        command: true,
    };

    /// Without Control or Command the shortcut would swallow ordinary typing.
    pub fn is_valid(&self) -> bool {
        (self.key.is_ascii_uppercase() || self.key.is_ascii_digit())
            && (self.control || self.command)
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (held, name) in [
            (self.control, "control"),
            (self.alt, "alt"),
            (self.shift, "shift"),
            (self.command, "command"),
        ] {
            if held {
                write!(f, "{name}+")?;
            }
        }
        write!(f, "{}", self.key)
    }
}

impl FromStr for Shortcut {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let mut parts = text.rsplit('+');
        let mut key = parts.next().ok_or(())?.chars();
        let mut shortcut = Self {
            key: key.next().ok_or(())?,
            control: false,
            alt: false,
            shift: false,
            command: false,
        };
        for modifier in parts {
            *match modifier {
                "control" => &mut shortcut.control,
                "alt" => &mut shortcut.alt,
                "shift" => &mut shortcut.shift,
                "command" => &mut shortcut.command,
                _ => return Err(()),
            } = true;
        }
        (key.next().is_none() && shortcut.is_valid())
            .then_some(shortcut)
            .ok_or(())
    }
}
