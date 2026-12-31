use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

type Logger = unsafe extern "C" fn(u32, usize, usize, usize, usize, u32);

// Forced by macOS: its allocator calls `malloc_logger`, when that is set, for each allocation and
// release, also of code that is not Rust.
unsafe extern "C" {
    static mut malloc_logger: Option<Logger>;
}

// Forced by macOS: the first use of a thread-local allocates, so the marks are in a plain table.
static MARKED_THREADS: [AtomicUsize; 32] = [const { AtomicUsize::new(0) }; 32];
static CALLS: AtomicU64 = AtomicU64::new(0);

fn this_thread() -> usize {
    // SAFETY: takes no arguments and cannot fail.
    unsafe { libc::pthread_self() }
}

unsafe extern "C" fn log(_: u32, _: usize, _: usize, _: usize, _: usize, _: u32) {
    let thread = this_thread();
    if MARKED_THREADS
        .iter()
        .any(|marked| marked.load(Ordering::Relaxed) == thread)
    {
        CALLS.fetch_add(1, Ordering::Relaxed);
    }
}

pub(crate) fn calls_on_marked_threads<R>(work: impl FnOnce() -> R) -> (R, u64) {
    // SAFETY: one aligned word, always written with the same value. The allocator only reads it.
    unsafe { (&raw mut malloc_logger).write_volatile(Some(log)) };
    let thread = this_thread();
    let slot = MARKED_THREADS
        .iter()
        .find(|slot| {
            slot.compare_exchange(0, thread, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
        })
        .expect("a free mark");
    let before = CALLS.load(Ordering::SeqCst);
    let result = work();
    let calls = CALLS.load(Ordering::SeqCst) - before;
    slot.store(0, Ordering::SeqCst);
    (result, calls)
}

pub(crate) fn bytes_in_this_process() -> usize {
    // SAFETY: the name ends with a zero byte.
    let sanitizer = unsafe {
        let name = c"__sanitizer_get_current_allocated_bytes";
        libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr())
    };
    // Forced by Address Sanitizer: the system's count never goes down under it.
    if !sanitizer.is_null() {
        // SAFETY: the signature is that of sanitizer/allocator_interface.h.
        let in_use: extern "C" fn() -> usize = unsafe { std::mem::transmute(sanitizer) };
        return in_use();
    }
    // SAFETY: plain numbers, for which zero is a valid value.
    let mut statistics: libc::malloc_statistics_t = unsafe { std::mem::zeroed() };
    // SAFETY: the pointer is valid for the call. No zone means all of them.
    unsafe { libc::malloc_zone_statistics(std::ptr::null_mut(), &raw mut statistics) };
    statistics.size_in_use
}
