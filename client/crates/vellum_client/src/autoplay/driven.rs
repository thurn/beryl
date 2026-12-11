//! The session a run plays against, behind a trait so that a test can put a session that
//! misbehaves in place of the usual `SyncSession`.

use app_client::Input;
use app_client::command::SessionCommand;
use vellum_session::Progress;

use super::{OPPONENT, Run, Start};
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

/// The usual session: a `SyncSession` of the run's deck, seed and seat against `OPPONENT`, or
/// at the run's card spec moment (`scenario_session`).
pub(super) fn sync_session(run: &Run) -> Result<Box<dyn Driven>, String> {
    match &run.start {
        Start::Deck { deck } => SyncSession::seated(deck, OPPONENT, run.seed, run.seat)
            .map(|session| Box::new(session) as Box<dyn Driven>),
        Start::Scenario { card, scenario } => scenario_session(card, scenario, run),
    }
}

/// A `SyncSession` at the card spec moment `scenario` of `card`, seen from the run's seat,
/// started as `just client spec` starts it live. Its other seat plays the moment's scripts.
fn scenario_session(card: &str, scenario: &str, run: &Run) -> Result<Box<dyn Driven>, String> {
    SyncSession::scenario(card, scenario, run.seat)
        .map(|session| Box::new(session) as Box<dyn Driven>)
}
