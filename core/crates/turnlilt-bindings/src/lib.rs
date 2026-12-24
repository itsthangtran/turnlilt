//! Typed FFI for native Turnlilt clients. Converts values and errors, owns no policy or storage.

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use turnlilt_core::{Core, CoreError, ErrorCode, Preferences, Subscription};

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

/// See `turnlilt_core::Shortcut`. `key` is one character, `A` to `Z` or `0` to `9`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Shortcut {
    pub key: String,
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    pub command: bool,
}

impl From<turnlilt_core::Shortcut> for Shortcut {
    fn from(shortcut: turnlilt_core::Shortcut) -> Self {
        Self {
            key: shortcut.key.into(),
            control: shortcut.control,
            alt: shortcut.alt,
            shift: shortcut.shift,
            command: shortcut.command,
        }
    }
}

impl From<Shortcut> for turnlilt_core::Shortcut {
    fn from(shortcut: Shortcut) -> Self {
        let mut key = shortcut.key.chars();
        Self {
            // The core rejects the placeholder as an invalid key.
            key: match (key.next(), key.next()) {
                (Some(key), None) => key,
                _ => '\0',
            },
            control: shortcut.control,
            alt: shortcut.alt,
            shift: shortcut.shift,
            command: shortcut.command,
        }
    }
}

/// The saved panel position stays in the core. Ask for a place with `panel_frame`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PreferencesState {
    pub hide_shortcut: Option<Shortcut>,
    pub revision: u64,
}

impl From<Preferences> for PreferencesState {
    fn from(preferences: Preferences) -> Self {
        Self {
            hide_shortcut: preferences.hide_shortcut.map(Into::into),
            revision: preferences.revision,
        }
    }
}

/// Global points with the origin at the top left and y growing downward.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl From<Rect> for turnlilt_core::Rect {
    fn from(rect: Rect) -> Self {
        Self {
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
        }
    }
}

impl From<turnlilt_core::Rect> for Rect {
    fn from(rect: turnlilt_core::Rect) -> Self {
        Self {
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
        }
    }
}

/// See `turnlilt_core::Display`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Display {
    pub id: String,
    pub visible: Rect,
    /// The index in the same list of the display whose picture this one repeats.
    pub mirrors: Option<u32>,
    pub has_camera: bool,
    pub is_current: bool,
}

fn core_displays(displays: Vec<Display>) -> Vec<turnlilt_core::Display> {
    displays
        .into_iter()
        .map(|display| turnlilt_core::Display {
            id: display.id,
            visible: display.visible.into(),
            mirrors: display.mirrors,
            has_camera: display.has_camera,
            is_current: display.is_current,
        })
        .collect()
}

/// See `turnlilt_core::PanelEvent`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum PanelEvent {
    MeetingStarted { meeting: String },
    MeetingSwitched { from: String, to: String },
    MeetingEnded { meeting: String },
    SharingStarted { share: String },
    SharingEnded { share: String },
    Hide,
    Show,
    ConfirmShow { warning: u64 },
    CancelShow { warning: u64 },
}

impl From<PanelEvent> for turnlilt_core::PanelEvent {
    fn from(event: PanelEvent) -> Self {
        match event {
            PanelEvent::MeetingStarted { meeting } => Self::MeetingStarted { meeting },
            PanelEvent::MeetingSwitched { from, to } => Self::MeetingSwitched { from, to },
            PanelEvent::MeetingEnded { meeting } => Self::MeetingEnded { meeting },
            PanelEvent::SharingStarted { share } => Self::SharingStarted { share },
            PanelEvent::SharingEnded { share } => Self::SharingEnded { share },
            PanelEvent::Hide => Self::Hide,
            PanelEvent::Show => Self::Show,
            PanelEvent::ConfirmShow { warning } => Self::ConfirmShow { warning },
            PanelEvent::CancelShow { warning } => Self::CancelShow { warning },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Presentation {
    NoMeeting,
    HiddenByUser,
    HiddenForSharing,
    Visible,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct PanelState {
    pub presentation: Presentation,
    /// Set while the user must confirm that others may see suggestions.
    pub warning: Option<u64>,
    pub revision: u64,
}

impl From<turnlilt_core::PanelState> for PanelState {
    fn from(state: turnlilt_core::PanelState) -> Self {
        Self {
            presentation: match state.presentation {
                turnlilt_core::Presentation::NoMeeting => Presentation::NoMeeting,
                turnlilt_core::Presentation::HiddenByUser => Presentation::HiddenByUser,
                turnlilt_core::Presentation::HiddenForSharing => Presentation::HiddenForSharing,
                turnlilt_core::Presentation::Visible => Presentation::Visible,
            },
            warning: state.warning,
            revision: state.revision,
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

    pub fn set_hide_shortcut(
        &self,
        request_id: String,
        shortcut: Option<Shortcut>,
    ) -> Result<PreferencesState, TurnliltError> {
        let shortcut = shortcut.map(Into::into);
        Ok(self.0.set_hide_shortcut(&request_id, shortcut)?.into())
    }

    /// Persists the position from the last `panel_moved`.
    pub fn save_panel_placement(
        &self,
        request_id: String,
    ) -> Result<PreferencesState, TurnliltError> {
        Ok(self.0.save_panel_placement(&request_id)?.into())
    }

    /// Never waits for the disk, so the UI thread may call it.
    pub fn panel_event(&self, event: PanelEvent) -> PanelState {
        self.0.panel_event(event.into()).into()
    }

    /// Never waits for the disk, so the UI thread may call it.
    pub fn panel_frame(&self, displays: Vec<Display>, width: f64, height: f64) -> Option<Rect> {
        self.0
            .panel_frame(&core_displays(displays), width, height)
            .map(Into::into)
    }

    /// Never waits for the disk, so the UI thread may call it.
    pub fn panel_moved(&self, displays: Vec<Display>, frame: Rect) -> bool {
        self.0.panel_moved(&core_displays(displays), frame.into())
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
