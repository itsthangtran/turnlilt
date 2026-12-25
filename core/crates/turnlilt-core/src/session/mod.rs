//! The session coordinator: Start, Stop, Switch, sleep and Quit for local meetings
//! (docs/architecture/session-lifecycle.md). It decides, and performs nothing itself.
//!
//! The runtime holds one coordinator behind one lock and calls `Coordinator::apply(event, now, gates)` for every
//! user action, device or store reply and passed deadline. The call never waits. It returns the
//! [`Effect`]s to perform, in order. The runtime queues them before it releases the lock, performs
//! them without it and reports each result as another [`Event`]. The only work done inside the
//! call is opening and closing the [`Gates`], which is one atomic operation per input.
//!
//! `core/mutations/README.md` maps each action and property of `formal/SessionLifecycle.tla` to
//! the code here and to its test.

mod coordinator;
mod types;

pub use coordinator::Coordinator;
pub use types::*;

#[cfg(test)]
mod tests;
