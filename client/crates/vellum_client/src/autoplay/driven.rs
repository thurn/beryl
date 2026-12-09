//! The session a run plays against, behind a trait so that a test can put a session that
//! misbehaves in place of the usual `SyncSession`.

use app_client::Input;
use app_client::command::SessionCommand;
use vellum_session::Progress;

use super::{OPPONENT, Run};
use crate::session::Session;
use crate::sync::SyncSession;

/// The session a run plays against: a `SyncSession`, or a test's stand-in that misbehaves.
pub trait Driven {
    /// Runs `command`, queuing what it sends back for `take`.
    fn send(&mut self, command: SessionCommand);
    /// Every input queued since the last call, oldest first.
    fn take(&mut self) -> Vec<Input>;
    /// Where the game in progress stands, if one is.
    fn progress(&self) -> Option<Progress>;
    /// Ends the session's game.
    fn end(&mut self);
}

impl Driven for SyncSession {
    fn send(&mut self, command: SessionCommand) {
        SyncSession::send(self, command);
    }

    fn take(&mut self) -> Vec<Input> {
        SyncSession::take(self)
    }

    fn progress(&self) -> Option<Progress> {
        SyncSession::progress(self)
    }

    fn end(&mut self) {
        Session::end(self);
    }
}

/// Opens the session a run plays against, or says why it cannot.
pub type Opens = Box<dyn FnOnce(&Run) -> Result<Box<dyn Driven>, String>>;

/// The usual session: a `SyncSession` of the run's deck, seed and seat against `OPPONENT`.
pub(super) fn sync_session(run: &Run) -> Result<Box<dyn Driven>, String> {
    SyncSession::seated(&run.deck, OPPONENT, run.seed, run.seat)
        .map(|session| Box::new(session) as Box<dyn Driven>)
}
