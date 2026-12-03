//! A failed write of the player's data shows the notice that saving failed once per run, however
//! many writes fail. The hook that sends it is process-wide, so a test that sets it, directly or
//! by starting a live app, holds [`hook_lock`] while it runs.

use std::sync::mpsc::{Receiver, channel};
use std::sync::{Mutex, MutexGuard, PoisonError};

use app_client::{Failure, Input};
use beryl_client::app::journal::report_write_failures;
use beryl_host::Inbox;
use beryl_session::journal;

static HOOK: Mutex<()> = Mutex::new(());

/// Keeps other tests from setting the write failure hook until it is dropped.
pub(super) fn hook_lock() -> MutexGuard<'static, ()> {
    HOOK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Sets the hook a running app sets, sending to the returned receiver, so that a test's bare
/// `session::Live` reports its failed writes as the app would. Hold the guard for the test.
pub(super) fn reporting_write_failures() -> (MutexGuard<'static, ()>, Receiver<Input>) {
    let guard = hook_lock();
    let (sender, inputs) = channel();
    report_write_failures(Inbox::new(sender, || true));
    (guard, inputs)
}

#[test]
fn several_failed_writes_show_one_save_failed_notice() {
    let (_guard, inputs) = reporting_write_failures();
    let error = std::io::Error::other("no space left on device");
    journal::write_failed("replay", &error);
    journal::write_failed("ledger", &error);
    let notices: Vec<Input> = inputs.try_iter().collect();
    assert_eq!(notices, [Input::Failure(Failure::SaveFailed)]);
}
