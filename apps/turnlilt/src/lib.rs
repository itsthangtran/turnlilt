//! The Turnlilt Mac app. It opens the core directly, shows its state with Rune, and reports what
//! the user and macOS do. The core decides what is stored and what may be on the screen.

pub mod app;
pub mod controls;
pub mod launch;
pub mod meeting_text;
pub mod messages;
pub mod note;
#[cfg(test)]
mod note_samples;
pub mod note_window;
pub mod platform;
pub mod saves;
pub mod settings;
pub mod sharing_warning;
pub mod stand_in;
#[cfg(test)]
mod testing;
pub mod theme;
pub mod windows;
