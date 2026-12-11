//! A session that answers on the calling thread, for tests that must repeat a run exactly.
//!
//! The app's session (`crate::session::spawn`) runs `Live` on a thread of its own, the game on
//! another and the AI's search on more, so what a run does depends on how those threads are
//! scheduled. `SyncSession` runs the same `Live`, with every `SessionCommand` handled as the
//! app handles it, but its `Sessions` plays each game on the thread that sends the command
//! (`Sessions::on_calling_thread`) and every agent searches serially at a small budget
//! (`BUDGET`). `send` plays the game on to the human's next decision before it returns, and
//! queues the views it emitted and the command's reply for the client to take (`take`). A game
//! is then a function of its seed and the commands sent.
//!
//! It keeps no replays, ledger or bug reports, as `Live::new` keeps none without data folders.

use std::cell::OnceCell;
use std::sync::mpsc::{Receiver, Sender, channel};

use app_client::Input;
use app_client::command::{Reply, SessionCommand};
use vellum_host::Inbox;
use vellum_search::Budget;
use vellum_session::{Progress, Seat};

use crate::session::{Live, Session};

/// The search budget of every agent in a `SyncSession`'s games: one tree on the calling thread,
/// so that a search draws only on its seed, and few rollouts, so that a whole game plays in
/// seconds.
pub const BUDGET: Budget = Budget {
    iterations: 64,
    trees: 1,
    parallel: false,
};

/// `Live` played on the calling thread. Every input it would send the host's inbox is queued
/// for `take`, in the order the app's session thread would have sent it.
pub struct SyncSession {
    live: Live,
    /// A headless driver can ask for progress on every frame. The game only advances
    /// during a command, so keep the position hash between commands.
    progress: OnceCell<Option<Progress>>,
    /// Where `send` queues a command's reply, after the views the command emitted.
    replies: Sender<Input>,
    queued: Receiver<Input>,
}

impl SyncSession {
    /// A session that starts a game of `deck` (a key in `vellum_protocol::DECKS`) against the
    /// agent `opponent`, dealt from `seed`, with the client answering the human's decisions.
    /// The game's first views, up to the human's first decision, are queued when this returns,
    /// with the card records and agents `Live::begin` sends.
    ///
    /// # Errors
    ///
    /// When `deck` is not a known key, naming the valid keys.
    pub fn new(deck: &str, opponent: &str, seed: u64) -> Result<Self, String> {
        Self::seated(deck, opponent, seed, Seat::P0)
    }

    /// As `new`, with the client answering for the player in `seat`, who plays first when it
    /// is `Seat::P0` and the seed gives them the play.
    ///
    /// # Errors
    ///
    /// When `deck` is not a known key, naming the valid keys.
    pub fn seated(deck: &str, opponent: &str, seed: u64, seat: Seat) -> Result<Self, String> {
        let mut start =
            vellum_session::start_game(deck, opponent, seed).map_err(|error| error.to_string())?;
        start.human = Some(seat);
        start.agents = vellum_session::StartGame::others(start.seats(), start.human, opponent);
        let (replies, queued) = channel();
        let live = Live::new(None, Inbox::new(replies.clone(), || true))
            .on_calling_thread(BUDGET)
            .playing(start);
        let mut session = Self {
            live,
            progress: OnceCell::new(),
            replies,
            queued,
        };
        session.live.begin();
        Ok(session)
    }

    /// A session at the card spec moment `moment` of the card `card` (by its name or slug),
    /// started as `just client spec` starts it live (`playground::scenario`), with the client
    /// answering for the player in `seat` once the moment's own actions are taken. The views
    /// up to the viewer's first live decision are queued when this returns. Views made while
    /// the moment was being set up are never sent, and the card records come with the views.
    ///
    /// # Errors
    ///
    /// When the card has no such moment, or its game cannot be set up or started.
    #[cfg(feature = "tools")]
    pub fn scenario(card: &str, moment: &str, seat: Seat) -> Result<Self, String> {
        let (prepared, shown) = crate::playground::scenario(card, moment, seat)?;
        let (replies, queued) = channel();
        let mut live = Live::showing(None, Inbox::new(replies.clone(), || true), shown)
            .on_calling_thread(BUDGET);
        live.start_prepared(prepared)?;
        Ok(Self {
            live,
            progress: OnceCell::new(),
            replies,
            queued,
        })
    }

    /// Runs `command` as the session thread would, and queues its reply after the views it
    /// emitted.
    pub fn send(&mut self, command: SessionCommand) {
        let reply = self.run(command);
        // This session holds the receiving end, so the send cannot fail.
        let _ = self.replies.send(Input::Reply(reply));
    }

    /// Every input queued since the last call, oldest first: what the host's inbox would hold.
    pub fn take(&mut self) -> Vec<Input> {
        self.queued.try_iter().collect()
    }

    /// Where the game in progress stands: its position's hash and how many decisions it has
    /// recorded. None with no game in progress, or once it has ended.
    #[must_use]
    pub fn progress(&self) -> Option<Progress> {
        *self.progress.get_or_init(|| self.live.progress())
    }
}

/// `new` has already begun the session, so `begin` does nothing more.
impl Session for SyncSession {
    fn run(&mut self, command: SessionCommand) -> Reply {
        self.progress.take();
        self.live.run(command)
    }

    fn end(&mut self) {
        self.progress.take();
        self.live.end();
    }
}
