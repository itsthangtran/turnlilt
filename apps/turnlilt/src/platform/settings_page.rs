use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSString, NSURL};

use crate::meeting_text::Fix;

const fn address(page: Fix) -> &'static str {
    match page {
        Fix::MicrophoneAccess => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
        }
        Fix::SystemAudioAccess => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
        }
        Fix::Sound => "x-apple.systempreferences:com.apple.Sound-Settings.extension",
    }
}

/// Returns whether macOS opened it.
pub fn open_settings_page(page: Fix) -> bool {
    NSURL::URLWithString(&NSString::from_str(address(page)))
        .is_some_and(|url| NSWorkspace::sharedWorkspace().openURL(&url))
}
