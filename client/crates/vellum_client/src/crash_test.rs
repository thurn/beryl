//! Deliberate faults for `--crash-test`, which only a tools build has: the native crashes that
//! never reach a panic hook, so that a test can check that each one leaves a minidump in the
//! spool.

/// A way to crash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// A write through a null pointer: a segmentation fault.
    Null,
    /// The platform's C runtime abort.
    Abort,
    /// Unbounded recursion: a stack overflow.
    StackOverflow,
}

impl Fault {
    /// The fault a word names: `null`, `abort` or `stack-overflow`.
    ///
    /// # Errors
    ///
    /// When the word names no fault.
    pub fn parse(word: &str) -> Result<Self, String> {
        match word {
            "null" => Ok(Self::Null),
            "abort" => Ok(Self::Abort),
            "stack-overflow" => Ok(Self::StackOverflow),
            word => Err(format!(
                "--crash-test {word}: a fault is null, abort or stack-overflow"
            )),
        }
    }
}

/// Crashes the process as `fault` says.
pub fn fault(fault: Fault) -> ! {
    match fault {
        Fault::Null => {
            // The dump writer can read this stack slot while the child is faulting.
            if let Ok(marker) = std::env::var("VELLUM_CRASH_TEST_STACK") {
                let mut stack = [0; 64];
                for (byte, marker) in stack.iter_mut().zip(marker.bytes()) {
                    *byte = marker;
                }
                std::hint::black_box(&mut stack);
            }
            let pointer = std::hint::black_box(std::ptr::null_mut::<u64>());
            #[expect(unsafe_code, reason = "the write through a null pointer is the test")]
            unsafe {
                pointer.write_volatile(1);
            }
            unreachable!("a write through a null pointer returned");
        }
        #[cfg(not(windows))]
        Fault::Abort => std::process::abort(),
        #[cfg(windows)]
        Fault::Abort => crt_abort(),
        Fault::StackOverflow => {
            let depth = recurse(std::hint::black_box(0));
            unreachable!("unbounded recursion returned at depth {depth}");
        }
    }
}

/// The Windows crash handler catches the C runtime's `SIGABRT`. Rust's abort uses a fast fail
/// that terminates the process before any in-process exception handler runs.
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "the test deliberately calls the C runtime's abort"
)]
fn crt_abort() -> ! {
    unsafe extern "C" {
        fn abort() -> !;
    }
    // SAFETY: `abort` takes no arguments and never returns.
    unsafe { abort() }
}

/// Calls itself until the stack runs out, keeping a frame's worth of data live on each call so
/// the compiler cannot turn the recursion into a loop.
#[expect(unconditional_recursion, reason = "the stack overflow is the test")]
#[inline(never)]
fn recurse(depth: u64) -> u64 {
    let frame = std::hint::black_box([depth; 64]);
    recurse(depth + 1) + frame[63]
}
