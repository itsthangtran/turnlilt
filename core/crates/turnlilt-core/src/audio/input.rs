//! What the core asks of a capture device. Each platform implements it in its own crate.

use std::fmt;

use super::{Consumer, Gate};

/// One selected input for one session. It opens at most once.
///
/// Every call returns at once. The input reports what happened as [`InputEvent`]s, one at a time
/// and in order, from its own thread. A device that never answers causes no event, so the caller
/// sets the deadlines. Dropping the input closes the device.
pub trait CaptureInput: Send {
    /// Looks for the device and its permission, and asks the user if nobody has yet. Records
    /// nothing. Pins the device that a later `open` uses. Answers [`InputEvent::Checked`].
    fn check(&mut self);

    /// Like `check`, but for a switch, while another meeting still records. Plays, taps and opens
    /// nothing, so it answers [`InputAccess::Unknown`] where only a test could tell. No `open` may
    /// follow.
    fn look(&mut self);

    /// Answers [`InputEvent::Opened`] or [`InputEvent::NotOpened`]. Fails unless a check passed.
    fn open(&mut self);

    /// Answers [`InputEvent::Closed`]. While the device is opening, that comes after its answer.
    fn close(&mut self);
}

/// Receives the events of one input, on that input's own thread.
pub type Report = Box<dyn FnMut(InputEvent) + Send>;

pub enum InputEvent {
    /// The check of system audio hears nothing although it should: macOS may be asking the user, or
    /// access may be off, and macOS does not say which. The check goes on and passes as soon as
    /// access works. Sent at most once, and never for a microphone, whose question blocks the check.
    NeedsAccess,
    Checked(Result<InputAccess, InputProblem>),
    /// The device has started. Its first batch may take seconds, and frames count once the gate is
    /// open. If no batch comes, the input ends with [`EndCause::NoCallbacks`].
    Opened {
        /// Frames per second.
        rate: u32,
        consumer: Consumer,
        gate: Gate,
    },
    /// Nothing is running.
    NotOpened(InputProblem),
    /// Since when the sound of the Mac has been exactly zero, on the clock of `Batch::host_time`.
    /// Sent once this has lasted five seconds, and with `None` at the first sound after that. Only
    /// for system audio. It never means a failure: a Mac that plays nothing and one that withholds
    /// its sound look the same.
    Silent {
        since: Option<u64>,
    },
    /// The microphone was lost, and the input tries to reach the same device again. Sent at once with
    /// the cause, again when the cause changes, and with `None` when its audio has come again. The
    /// same `Consumer` goes on, with a gap. It may take minutes and end in [`InputEvent::Ended`].
    Away {
        cause: Option<EndCause>,
    },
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
            Self::NeedsAccess => write!(f, "NeedsAccess"),
            Self::Checked(result) => write!(f, "Checked({result:?})"),
            Self::Opened { rate, .. } => write!(f, "Opened({rate})"),
            Self::NotOpened(problem) => write!(f, "NotOpened({problem:?})"),
            Self::Silent { since } => write!(f, "Silent({since:?})"),
            Self::Away { cause } => write!(f, "Away({cause:?})"),
            Self::Ended(cause) => write!(f, "Ended({cause:?})"),
            Self::Closed { overloads } => write!(f, "Closed({overloads})"),
        }
    }
}

/// What a check that passed knows about access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputAccess {
    Works,
    /// The check could not test it, for example because the sound output did not start. A recording
    /// may start. If it stays [silent](InputEvent::Silent), access may be off.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputProblem {
    /// The user or an administrator does not allow it.
    Denied,
    NotConnected,
    /// This version of the system, or this device, cannot be recorded.
    Unsupported,
    /// The system refused for another reason.
    Failed,
}

/// Why an input ended by itself or is away. Silence is never a reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
    /// The user withdrew the permission for the microphone. It gives zeros since then. System audio
    /// has no such signal and reports [`InputEvent::Silent`] instead.
    AccessLost {
        /// The last moment at which it was allowed, on the clock of `Batch::host_time`. The zeros
        /// after it may have replaced sound.
        since: u64,
    },
}
