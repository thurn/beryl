//! The session thread's panic-containing loop.
//!
//! A panic in [`Session::begin`], [`Session::run`] or [`Session::save_bug`] is caught here so the
//! session thread stays alive. On a panic, the panic is written to the journal, the client is told
//! with `Input::Failure(Failure::GameStopped)`, the broken session is dropped, and `make` builds a
//! fresh session on the same thread without calling `begin`. The rebuilt session starts with no
//! game, and the player can resume the newest unfinished game with the notice's Resume button.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::Receiver;

use app_client::{Failure, Input};
use serde_json::json;
use vellum_host::Inbox;
use vellum_session::journal;

use super::{Session, Work};

/// Runs the session loop on the session thread, rebuilding the session with `make` after any
/// panic in `begin`, `run` or `save_bug`.
pub(super) fn run<S: Session>(
    mut make: impl FnMut() -> S,
    commands: Receiver<Work>,
    inbox: &Inbox,
) {
    let mut session = Some(make());
    let began = catch_unwind(AssertUnwindSafe(|| {
        session.as_mut().expect("session built").begin();
    }));
    if let Err(payload) = began
        && !recover(&mut session, &mut make, inbox, "begin", &*payload)
    {
        return;
    }
    for work in commands {
        let step = match &work {
            Work::Command(_) => "run",
            Work::Bug(_) => "save_bug",
            Work::StartScreenReady => "start_screen_ready",
        };
        let answer = catch_unwind(AssertUnwindSafe(|| {
            let session = session.as_mut().expect("session built");
            match work {
                Work::Command(command) => Some(Input::Reply(session.run(command))),
                Work::Bug(job) => Some(Input::BugSaved(session.save_bug(*job))),
                Work::StartScreenReady => {
                    session.start_screen_ready();
                    None
                }
            }
        }));
        match answer {
            Ok(None) => {}
            Ok(Some(input)) => {
                if !inbox.send(input) {
                    break;
                }
            }
            Err(payload) => {
                if !recover(&mut session, &mut make, inbox, step, &*payload) {
                    break;
                }
            }
        }
    }
    if let Some(mut session) = session {
        let _ = catch_unwind(AssertUnwindSafe(|| session.end()));
    }
}

/// Journals a panic from `step`, tells the client the game stopped, drops the broken session,
/// and builds a fresh one without calling `begin`. Returns `false` if the inbox is closed.
fn recover<S: Session>(
    session: &mut Option<S>,
    make: &mut impl FnMut() -> S,
    inbox: &Inbox,
    step: &str,
    payload: &(dyn Any + Send),
) -> bool {
    journal::error(
        "session",
        "the session thread panicked and was restarted",
        json!({ "step": step, "panic": panic_message(payload) }),
    );
    // Drop the broken session before rebuilding so any files or locks it held are released.
    let broken = session.take();
    let _ = catch_unwind(AssertUnwindSafe(|| drop(broken)));
    if !inbox.send(Input::Failure(Failure::GameStopped)) {
        return false;
    }
    *session = Some(make());
    true
}

fn panic_message(payload: &(dyn Any + Send)) -> &str {
    if let Some(message) = payload.downcast_ref::<&str>() {
        message
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message
    } else {
        "no message"
    }
}
