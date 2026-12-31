use super::sessions::{self, Outcome};
use crate::session::{self, OutcomeKind};
use crate::{CoreError, ErrorCode};

impl From<session::Source> for sessions::Source {
    fn from(source: session::Source) -> Self {
        match source {
            session::Source::Microphone => Self::Mic,
            session::Source::SystemAudio => Self::System,
        }
    }
}

impl From<sessions::Source> for session::Source {
    fn from(source: sessions::Source) -> Self {
        match source {
            sessions::Source::Mic => Self::Microphone,
            sessions::Source::System => Self::SystemAudio,
        }
    }
}

impl From<Outcome> for OutcomeKind {
    fn from(outcome: Outcome) -> Self {
        match outcome {
            Outcome::Saved => Self::Saved,
            Outcome::WordsMissing => Self::WordsMissing,
            Outcome::Recoverable => Self::Incomplete,
            Outcome::NothingTranscribed => Self::NothingTranscribed,
            Outcome::Failed => Self::NotSaved,
        }
    }
}

macro_rules! hex_id {
    ($($name:ident)+) => {$(
        impl From<session::$name> for sessions::$name {
            fn from(id: session::$name) -> Self {
                Self(format!("{:032x}", u128::from_be_bytes(id.0)))
            }
        }

        impl TryFrom<&sessions::$name> for session::$name {
            type Error = CoreError;

            fn try_from(id: &sessions::$name) -> Result<Self, CoreError> {
                u128::from_str_radix(&id.0, 16)
                    .map(|id| Self(id.to_be_bytes()))
                    .map_err(|_| CoreError::new(ErrorCode::StoreUnavailable))
            }
        }
    )+};
}

hex_id!(SessionId NoteId);
