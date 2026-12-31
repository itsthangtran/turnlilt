use std::fmt;

/// Stable, machine-readable failure codes. Clients branch on [`ErrorCode::as_str`], never on prose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorCode {
    CoreUnavailable,
    StoreUnavailable,
    StoreInUse,
    /// Opening needs a repair, such as finishing an interrupted recording, but the store file, its
    /// folder or the disk accepts no changes. The data is unchanged.
    StoreNotWritable,
    StoreIncompatible,
    StoreMigrationFailed,
    StoreWriteFailed,
    RequestInvalid,
    /// The name is empty, too long or has a line break.
    NameInvalid,
    /// Another folder of the Space has this name, perhaps in other case.
    NameTaken,
    /// The note or folder is gone.
    NotFound,
    /// The note records or saves.
    NoteInUse,
}

impl ErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CoreUnavailable => "core.unavailable",
            Self::StoreUnavailable => "store.unavailable",
            Self::StoreInUse => "store.in_use",
            Self::StoreNotWritable => "store.not_writable",
            Self::StoreIncompatible => "store.incompatible",
            Self::StoreMigrationFailed => "store.migration_failed",
            Self::StoreWriteFailed => "store.write_failed",
            Self::RequestInvalid => "request.invalid",
            Self::NameInvalid => "name.invalid",
            Self::NameTaken => "name.taken",
            Self::NotFound => "library.not_found",
            Self::NoteInUse => "note.in_use",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreError {
    code: ErrorCode,
    request_id: Option<String>,
}

impl CoreError {
    pub(crate) const fn new(code: ErrorCode) -> Self {
        Self {
            code,
            request_id: None,
        }
    }

    pub(crate) fn with_request(mut self, request_id: &str) -> Self {
        self.request_id = Some(request_id.to_owned());
        self
    }

    pub const fn code(&self) -> ErrorCode {
        self.code
    }

    pub fn request_id(&self) -> Option<&str> {
        self.request_id.as_deref()
    }
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code.as_str())
    }
}

impl std::error::Error for CoreError {}
