//! A global allocator that counts: the heap in use and its peak over the process, and, on a
//! thread that has armed it, every allocation, reallocation and free.
//!
//! A binary or test opts in with `#[global_allocator] static A: Counting = Counting;`.

// `GlobalAlloc` is an unsafe trait, so implementing it is unsafe code. Safety: every call is
// passed straight to `System` with the caller's own arguments, so `System`'s contract is the
// caller's; the counting around it only touches atomics and constant-initialised thread-locals,
// which never allocate and never unwind.
#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The counting allocator.
pub struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static EVENTS: Cell<u64> = const { Cell::new(0) };
}

fn grow(by: usize) {
    let now = LIVE.fetch_add(by, Ordering::Relaxed) + by;
    PEAK.fetch_max(now, Ordering::Relaxed);
}

fn shrink(by: usize) {
    LIVE.fetch_sub(by, Ordering::Relaxed);
}

fn note() {
    // `try_with`: the thread-locals may be gone while a thread exits.
    let _ = ARMED.try_with(|a| {
        if !a.get() {
            return;
        }
        let _ = EVENTS.try_with(|e| e.set(e.get() + 1));
        if TRACE.try_with(Cell::get).unwrap_or(false) {
            // Disarmed while the trace is taken: its own allocations re-enter this allocator,
            // which passes them through uncounted.
            a.set(false);
            if let Ok(mut first) = FIRST.lock()
                && first.is_none()
            {
                *first = Some(std::backtrace::Backtrace::force_capture().to_string());
            }
            a.set(true);
        }
    });
}

thread_local! {
    static TRACE: Cell<bool> = const { Cell::new(false) };
}

static FIRST: Mutex<Option<String>> = Mutex::new(None);

/// Like [`arm`], and the first counted call's backtrace is kept for [`take_trace`]. Slow.
pub fn arm_tracing() {
    TRACE.with(|t| t.set(true));
    arm();
}

/// The backtrace of the first call counted while tracing, if any; tracing stops.
pub fn take_trace() -> Option<String> {
    TRACE.with(|t| t.set(false));
    FIRST.lock().ok()?.take()
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's layout, as `GlobalAlloc::alloc` requires.
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            grow(layout.size());
            note();
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: as `alloc`.
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            grow(layout.size());
            note();
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` came from this allocator, which is `System`, with this layout.
        unsafe { System.dealloc(ptr, layout) };
        shrink(layout.size());
        note();
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: as `dealloc`, and `new_size` is the caller's.
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            shrink(layout.size());
            grow(new_size);
            note();
        }
        p
    }
}

/// Start counting this thread's allocator calls from zero.
pub fn arm() {
    EVENTS.with(|e| e.set(0));
    ARMED.with(|a| a.set(true));
}

/// Stop counting; the calls made on this thread since [`arm`].
pub fn disarm() -> u64 {
    ARMED.with(|a| a.set(false));
    EVENTS.with(Cell::get)
}

/// Bytes on the heap now, over every thread.
pub fn live() -> usize {
    LIVE.load(Ordering::Relaxed)
}

/// The most bytes on the heap at once since the process started or [`reset_peak`].
pub fn peak() -> usize {
    PEAK.load(Ordering::Relaxed)
}

/// Make the peak the heap in use now.
pub fn reset_peak() {
    PEAK.store(live(), Ordering::Relaxed);
}
