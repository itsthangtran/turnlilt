//! Typed FFI for native Turnlilt clients. Converts values and errors, owns no policy or storage.

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use turnlilt_core::{Core, CoreError, ErrorCode, Preferences, Subscription};

#[cfg(feature = "comparison")]
mod comparison;

uniffi::setup_scaffolding!();

include!(concat!(env!("OUT_DIR"), "/interface_hash.rs"));

/// Plain C symbol, readable before any UniFFI call, so the host can refuse a stale
/// bindings/library pair instead of reaching UniFFI's fatal checksum check.
#[unsafe(no_mangle)]
pub extern "C" fn turnlilt_bindings_interface_hash() -> u64 {
    INTERFACE_HASH
}

/// One variant carrying a stable code, so newer codes reach older clients as data.
#[derive(Debug, uniffi::Error)]
pub enum TurnliltError {
    Failed {
        code: String,
        request_id: Option<String>,
    },
}

impl fmt::Display for TurnliltError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self::Failed { code, .. } = self;
        f.write_str(code)
    }
}

impl From<CoreError> for TurnliltError {
    fn from(error: CoreError) -> Self {
        Self::Failed {
            code: error.code().as_str().to_owned(),
            request_id: error.request_id().map(str::to_owned),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct PreferencesState {
    pub keep_suggestions_floating: bool,
    pub revision: u64,
}

impl From<Preferences> for PreferencesState {
    fn from(preferences: Preferences) -> Self {
        Self {
            keep_suggestions_floating: preferences.keep_suggestions_floating,
            revision: preferences.revision,
        }
    }
}

/// Called on the core's event thread. Implementations hop to their own queue.
#[uniffi::export(foreign)]
pub trait PreferencesObserver: Send + Sync {
    fn preferences_changed(&self, state: PreferencesState);
}

struct Relay(Arc<dyn PreferencesObserver>);

impl turnlilt_core::PreferencesObserver for Relay {
    fn preferences_changed(&self, preferences: Preferences) {
        self.0.preferences_changed(preferences.into());
    }
}

#[derive(uniffi::Object)]
pub struct TurnliltCore(Core);

#[uniffi::export]
impl TurnliltCore {
    #[uniffi::constructor]
    pub fn open(profile_dir: String) -> Result<Arc<Self>, TurnliltError> {
        let path = Path::new(&profile_dir);
        if !path.is_absolute() {
            return Err(TurnliltError::Failed {
                code: ErrorCode::RequestInvalid.as_str().to_owned(),
                request_id: None,
            });
        }
        Ok(Arc::new(Self(Core::open(path)?)))
    }

    pub fn preferences(&self) -> Result<PreferencesState, TurnliltError> {
        Ok(self.0.preferences()?.into())
    }

    pub fn set_keep_suggestions_floating(
        &self,
        request_id: String,
        value: bool,
    ) -> Result<PreferencesState, TurnliltError> {
        Ok(self
            .0
            .set_keep_suggestions_floating(&request_id, value)?
            .into())
    }

    pub fn subscribe_preferences(
        &self,
        observer: Arc<dyn PreferencesObserver>,
    ) -> Arc<PreferencesSubscription> {
        Arc::new(PreferencesSubscription(
            self.0.subscribe(Arc::new(Relay(observer))),
        ))
    }
}

#[derive(uniffi::Object)]
pub struct PreferencesSubscription(Subscription);

#[uniffi::export]
impl PreferencesSubscription {
    /// No callback reaches the observer after this returns.
    pub fn cancel(&self) {
        self.0.cancel();
    }
}
