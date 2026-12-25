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
pub mod question;
pub mod reply;
pub mod sample;
pub mod saver;
pub mod settings;
pub mod sharing_warning;
#[cfg(test)]
mod testing;
pub mod theme;
pub mod windows;
