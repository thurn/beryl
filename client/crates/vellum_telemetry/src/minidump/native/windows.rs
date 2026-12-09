//! Captures Windows stack overflows before the OS tries to unwind the exhausted thread.

use std::io;
use std::sync::{Arc, Mutex};

use crash_handler::CrashContext;
use minidumper::Client;
use windows_sys::Win32::Foundation::STATUS_STACK_OVERFLOW;
use windows_sys::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
    RemoveVectoredExceptionHandler,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, GetCurrentProcess, GetCurrentThreadId, SetThreadStackGuarantee,
    TerminateProcess,
};

const _: () = assert!(super::MONITOR_CREATION_FLAGS == CREATE_NO_WINDOW);
const _: () = assert!(super::STACK_OVERFLOW_EXCEPTION == STATUS_STACK_OVERFLOW);

static CLIENT: Mutex<Option<Arc<Client>>> = Mutex::new(None);

/// Owns the Windows filter. The shared crash handler still captures the other exceptions.
pub(super) struct StackOverflow(usize);

impl StackOverflow {
    #[expect(
        unsafe_code,
        reason = "registers the Windows exception callback and stack reserve"
    )]
    pub(super) fn attach(client: &Arc<Client>) -> io::Result<Self> {
        let mut bytes = super::STACK_OVERFLOW_GUARANTEE_BYTES;
        // SAFETY: The guarantee writes to `bytes`. The callback has the Win32 exception ABI
        // and remains available until the handle is dropped.
        let handle = unsafe {
            SetThreadStackGuarantee(&raw mut bytes);
            AddVectoredExceptionHandler(1, Some(capture))
        };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        *crate::lock(&CLIENT) = Some(Arc::clone(client));
        Ok(Self(handle as usize))
    }
}

impl Drop for StackOverflow {
    #[expect(unsafe_code, reason = "removes the registered Win32 callback")]
    fn drop(&mut self) {
        // SAFETY: The handle comes from a successful AddVectoredExceptionHandler call.
        unsafe { RemoveVectoredExceptionHandler(self.0 as *const _) };
        *crate::lock(&CLIENT) = None;
    }
}

#[expect(
    unsafe_code,
    reason = "the OS provides the live exception and thread context"
)]
unsafe extern "system" fn capture(exception: *mut EXCEPTION_POINTERS) -> i32 {
    // SAFETY: The OS supplies both pointers for the duration of this exception callback.
    let code = unsafe { (*(*exception).ExceptionRecord).ExceptionCode };
    if !super::is_stack_overflow_exception(code) {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let Some(client) = CLIENT.try_lock().ok().and_then(|client| client.clone()) else {
        return EXCEPTION_CONTINUE_SEARCH;
    };
    let context = CrashContext {
        exception_pointers: exception.cast(),
        exception_code: code,
        process_id: std::process::id(),
        // SAFETY: Returns the ID of the thread running this callback.
        thread_id: unsafe { GetCurrentThreadId() },
    };
    if client.request_dump(&context).is_ok() {
        // SAFETY: The monitor has finished reading the crashed process. End it with the same
        // status that an unhandled stack overflow would use.
        unsafe { TerminateProcess(GetCurrentProcess(), code.cast_unsigned()) };
    }
    EXCEPTION_CONTINUE_SEARCH
}
