//! What the core asks of a capture device. Each platform implements it in its own crate.

use std::fmt;

use super::{Consumer, Gate};

/// One selected input for one session. It opens at most once.
///
/// Every call returns at once. The input reports what happened as [`InputEvent`]s, one at a time
/// and in order, from its own thread. A device that never answers causes no event, so the caller
/// sets the deadlines. Dropping the input closes the device.
pub trait CaptureInput: Send {
    /// Looks for the device and its permission, and asks the user if nobody has yet. Opens
    /// nothing. Pins the device that a later `open` uses. Answers [`InputEvent::Checked`].
    fn check(&mut self);

    /// Answers [`InputEvent::Opened`] or [`InputEvent::NotOpened`]. Fails unless a check passed.
    fn open(&mut self);

    /// Answers [`InputEvent::Closed`]. While the device is opening, that comes after its answer.
    fn close(&mut self);
}

/// Receives the events of one input, on that input's own thread.
pub type Report = Box<dyn FnMut(InputEvent) + Send>;

pub enum InputEvent {
    Checked(Result<(), InputProblem>),
    /// The device calls back. Its frames count once the gate is open.
    Opened {
        /// Frames per second.
        rate: u32,
        consumer: Consumer,
        gate: Gate,
    },
    /// Nothing is running.
    NotOpened(InputProblem),
    /// No more frames will count. The input still has to be closed.
    Ended(EndCause),
    /// The device is released and no callback runs. Not sent while either is unknown.
    Closed {
        /// How often the system reported that a callback came too late. Lost frames show as gaps.
        overloads: u32,
    },
}

impl fmt::Debug for InputEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Checked(result) => write!(f, "Checked({result:?})"),
            Self::Opened { rate, .. } => write!(f, "Opened({rate})"),
            Self::NotOpened(problem) => write!(f, "NotOpened({problem:?})"),
            Self::Ended(cause) => write!(f, "Ended({cause:?})"),
            Self::Closed { overloads } => write!(f, "Closed({overloads})"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputProblem {
    /// The user or an administrator does not allow it.
    Denied,
    NotConnected,
    /// This version of the system, or this device, cannot be recorded.
    Unsupported,
    /// The system refused for another reason.
    Failed,
}

/// Why an input ended by itself. Silence is never a reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndCause {
    DeviceGone,
    /// The system stopped the device.
    Stopped,
    /// The audio service restarted, so every open device is void.
    ServiceRestarted,
    /// The device changed its sample rate, so its frames no longer fit the recording. A batch does
    /// not carry its rate, so the frames of about the last 100 ms may already have the new one.
    RateChanged,
    /// The device stopped delivering usable audio without saying so.
    NoCallbacks,
    /// The device counts its frames from an earlier number again, so they no longer fit.
    FramesRestarted,
}
