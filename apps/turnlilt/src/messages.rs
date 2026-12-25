//! Words for errors. The same error always gets the same words.

use turnlilt_core::{CoreError, ErrorCode};

pub const REQUEST_FAILED: &str = "Turnlilt couldn’t complete this request.";

/// Why the profile could not be opened or read.
pub fn profile_problem(error: &CoreError) -> &'static str {
    match error.code() {
        ErrorCode::StoreInUse => "Another copy of Turnlilt is using this profile.",
        ErrorCode::StoreIncompatible => "This profile needs a newer version of Turnlilt.",
        ErrorCode::StoreMigrationFailed => "Couldn’t update this profile. Your data is unchanged.",
        ErrorCode::StoreUnavailable => "Turnlilt couldn’t read this profile.",
        _ => REQUEST_FAILED,
    }
}
