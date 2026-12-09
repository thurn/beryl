//! The context the library's wake callback is given (`VellumConfig.wake` and `context`). The
//! library calls `wake` from any thread when an input arrives while the host may have paused
//! its ticks. The context is allocated once and never freed, because a library that has been
//! replaced may still call it late. Each library is started with the generation current at
//! the time, and a wake that names an older generation is ignored.

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};

/// The wake context: what to do on a wake, and the current generation.
pub struct WakeCell {
    send: Box<dyn Fn() + Send + Sync>,
    generation: AtomicU64,
}

impl WakeCell {
    /// A context, leaked for the life of the process, that calls `send` on each current wake.
    pub fn leak(send: impl Fn() + Send + Sync + 'static) -> &'static WakeCell {
        Box::leak(Box::new(WakeCell {
            send: Box::new(send),
            generation: AtomicU64::new(0),
        }))
    }

    /// The generation the next library is started with.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// Ends the current generation, before a new library starts, and returns the new one.
    pub fn advance(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// The pointer to pass as `VellumConfig.context`.
    pub fn context(&'static self) -> *mut c_void {
        std::ptr::from_ref(self).cast_mut().cast()
    }
}

/// The function to pass as `VellumConfig.wake`.
///
/// # Safety
///
/// `context` is a [`WakeCell::context`].
#[expect(unsafe_code, reason = "a C callback reading its context")]
pub unsafe extern "C" fn wake(context: *mut c_void, generation: u64) {
    if let Err(payload) = catch_unwind(AssertUnwindSafe(|| {
        if context.is_null() {
            return;
        }
        // SAFETY: the context is a leaked `WakeCell`, which lives for the process and is only
        // read through shared references.
        let cell = unsafe { &*context.cast::<WakeCell>() };
        if generation == cell.generation() {
            (cell.send)();
        }
    })) && let Err(nested) = catch_unwind(AssertUnwindSafe(move || drop(payload)))
    {
        std::mem::forget(nested);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    use super::*;

    #[test]
    #[expect(unsafe_code, reason = "calling the C callback as the library would")]
    fn a_wake_from_an_older_generation_is_ignored() {
        let woken = Arc::new(AtomicUsize::new(0));
        let cell = WakeCell::leak({
            let woken = Arc::clone(&woken);
            move || {
                woken.fetch_add(1, Ordering::Relaxed);
            }
        });
        let first = cell.generation();
        // SAFETY: the context is the cell's.
        unsafe { wake(cell.context(), first) };
        assert_eq!(woken.load(Ordering::Relaxed), 1);
        let second = cell.advance();
        assert_ne!(first, second);
        // SAFETY: as above.
        unsafe {
            wake(cell.context(), first);
            wake(std::ptr::null_mut(), second);
        }
        assert_eq!(
            woken.load(Ordering::Relaxed),
            1,
            "the old library's wake is ignored"
        );
        // SAFETY: as above.
        unsafe { wake(cell.context(), second) };
        assert_eq!(woken.load(Ordering::Relaxed), 2);
    }

    struct PanickingPayload;

    impl Drop for PanickingPayload {
        fn drop(&mut self) {
            panic!("payload drop panicked");
        }
    }

    #[test]
    #[expect(unsafe_code, reason = "calling the C callback as the library would")]
    fn a_panicking_wake_callback_is_contained() {
        let cell = WakeCell::leak(|| {
            std::panic::panic_any(PanickingPayload);
        });
        let generation = cell.generation();
        // SAFETY: the context is the cell's.
        unsafe { wake(cell.context(), generation) };
    }
}
