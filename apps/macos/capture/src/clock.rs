//! The clock that all inputs share, and the scheduling of audio threads.

use std::sync::OnceLock;
use std::time::Duration;

use mach2::kern_return::KERN_SUCCESS;
use mach2::mach_time::{
    mach_absolute_time, mach_timebase_info, mach_timebase_info as Timebase, mach_wait_until,
};
use mach2::thread_policy::{
    THREAD_TIME_CONSTRAINT_POLICY, THREAD_TIME_CONSTRAINT_POLICY_COUNT, thread_policy_set,
    thread_time_constraint_policy,
};

/// Ticks to nanoseconds, as a fraction.
fn timebase() -> (u64, u64) {
    static TIMEBASE: OnceLock<(u64, u64)> = OnceLock::new();
    *TIMEBASE.get_or_init(|| {
        let mut base = Timebase { numer: 0, denom: 0 };
        // SAFETY: `base` is valid for writes. Apple documents no failure for a valid pointer.
        unsafe { mach_timebase_info(&raw mut base) };
        (base.numer.max(1).into(), base.denom.max(1).into())
    })
}

/// Converts Mach host time, as in Core Audio's time stamps. After the first call it only computes.
pub(crate) fn nanoseconds(ticks: u64) -> u64 {
    let (numerator, denominator) = timebase();
    (u128::from(ticks) * u128::from(numerator) / u128::from(denominator)) as u64
}

fn ticks(nanoseconds: u64) -> u64 {
    let (numerator, denominator) = timebase();
    (u128::from(nanoseconds) * u128::from(denominator) / u128::from(numerator)) as u64
}

/// The present on the clock of `Batch::host_time`, in nanoseconds. It stands still during sleep.
pub fn now() -> u64 {
    nanoseconds(host_time())
}

pub(crate) fn host_time() -> u64 {
    // SAFETY: takes no arguments and only reads a clock.
    unsafe { mach_absolute_time() }
}

/// Mach host time for a moment of `now`.
pub(crate) fn host_time_at(nanoseconds: u64) -> u64 {
    ticks(nanoseconds)
}

pub(crate) fn wait_until(host_time: u64) {
    // SAFETY: takes a plain number. An early return would only make one callback early.
    unsafe { mach_wait_until(host_time) };
}

/// Gives the current thread the scheduling of an audio thread. False when macOS refuses.
pub(crate) fn make_realtime(period: Duration) -> bool {
    let share =
        |part: u32| u32::try_from(ticks((period / part).as_nanos() as u64)).unwrap_or(u32::MAX);
    let mut policy = thread_time_constraint_policy {
        period: share(1),
        computation: share(10),
        constraint: share(2),
        preemptible: 1,
    };
    // SAFETY: the thread is the current one, and the pointer and count describe `policy`.
    let result = unsafe {
        thread_policy_set(
            libc::pthread_mach_thread_np(libc::pthread_self()),
            THREAD_TIME_CONSTRAINT_POLICY,
            (&raw mut policy).cast(),
            THREAD_TIME_CONSTRAINT_POLICY_COUNT,
        )
    };
    result == KERN_SUCCESS
}
