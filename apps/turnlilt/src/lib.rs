//! The Turnlilt Mac app. It opens the core directly, shows its state with Rune, and reports what
//! the user and macOS do. The core decides what is stored and what may be on the screen.

pub mod announce;
pub mod answers;
pub mod app;
pub mod caption_scroll;
pub mod captioner;
pub mod capture;
pub mod controls;
pub mod countdown;
pub mod launch;
pub mod library;
pub mod library_window;
pub mod meeting_text;
pub mod messages;
pub mod naming;
pub mod note;
#[cfg(test)]
mod note_samples;
pub mod note_text;
pub mod note_window;
pub mod panel_content;
pub mod platform;
pub mod project_choice;
pub mod project_page;
pub mod question;
pub mod sample;
pub mod sample_answers;
pub mod sample_speech;
pub mod sample_translation;
pub mod saver;
pub mod screen_share;
pub mod settings;
pub mod sharing_warning;
pub mod sidebar;
pub mod speaking_style;
pub mod switch_question;
#[cfg(test)]
mod testing;
pub mod theme;
pub mod windows;
pub mod worker;
