//! The seats of a game: the human's, which they may leave in a game of more than two, and
//! the agent that plays each of the others.

use vellum_engine::Seat;
use vellum_engine::event::LossCause;
use vellum_search::{AgentDecision, GameAgent};

use crate::protocol::PlayerView;
use crate::replay::Entry;

use super::{At, Boards, Game, on_board};

/// The agent that plays one seat.
pub(super) struct SeatAgent {
    pub(super) seat: Seat,
    pub(super) agent: Box<dyn GameAgent + Send>,
    /// The index among the agent's own of its next decision: how many of its decisions the
    /// game has applied, whether the agent made them or a replay answered them from the record,
    /// so a game resumed from its save asks the agent the decision it would have been asked
    /// had it never stopped.
    pub(super) next: AgentDecision,
}

impl Game {
    /// The view of the seat after the human's in turn order, with its script: what a review
    /// game publishes beside the human's, and what the fuzz test checks. At a table of two it
    /// is the human's opponent's.
    pub fn opponent_view(&mut self) -> PlayerView {
        let next = on_board!(&self.board, b => b.state.next_player(self.human));
        self.draw_for(next)
    }

    /// The view of `seat` of the latest update, with its script.
    pub fn view_for(&mut self, seat: Seat) -> PlayerView {
        self.draw_for(seat)
    }

    /// The human's seat, if the game has a human: none in a game every seat of which an agent
    /// plays.
    pub fn human(&self) -> Option<Seat> {
        (!self.spectator).then_some(self.human)
    }

    /// Whether `seat` is the human's, who answers its decisions.
    pub(super) fn human_decides(&self, seat: Seat) -> bool {
        !self.spectator && seat == self.human
    }

    /// Whether the human has left the game, which goes on without them (a game of more than
    /// two): they watch it from their seat, and are asked nothing more.
    pub(super) fn human_left(&self) -> bool {
        on_board!(&self.board, b => !b.state.players().contains(self.human))
    }

    /// What ends each AI seat's search, in seat order ([`crate::ai::effort`]): a time limit
    /// in a game of more than two players, a step budget in a game of two. Empty for a game
    /// set up from a prepared position, whose agents have no names.
    pub fn efforts(&self) -> Vec<(Seat, vellum_search::Effort)> {
        let seats = self.replay.decks.len();
        (self.replay.agents.iter())
            .filter_map(|(seat, name)| {
                Some((Seat::try_new(*seat)?, crate::ai::effort(name, seats)))
            })
            .collect()
    }

    /// The agent of `seat`.
    pub(super) fn agent(&self, seat: Seat) -> &SeatAgent {
        (self.agents.iter())
            .find(|a| a.seat == seat)
            .expect("an agent plays each seat the human does not")
    }

    /// [`Game::agent`], to change.
    pub(super) fn agent_mut(&mut self, seat: Seat) -> &mut SeatAgent {
        (self.agents.iter_mut())
            .find(|a| a.seat == seat)
            .expect("an agent plays each seat the human does not")
    }

    /// The human concedes the active game. A concession is taken where the game waits on a
    /// decision, the human's or the agent's (before the agent thinks), which a replay finds
    /// again. A cast in progress is taken back first ([`Game::cancel`]). After a subgame
    /// concession, the next view resumes the suspended game.
    pub fn concede(&mut self) -> Option<PlayerView> {
        // A human who has left the game watches it from their seat, and a game of agents alone
        // has nobody to concede: a concession then ends the watching, and the game stops.
        if self.spectator || self.human_left() {
            if matches!(self.at, At::Over { .. } | At::Stopped) {
                return None;
            }
            self.at = At::Stopped;
            return Some(self.view());
        }
        // A stopped game stands at the agent's decision it did not make, where a concession
        // is taken as at any agent decision: a session that closes stops its game, and the
        // human's concession still ends it.
        if !matches!(self.at, At::Agent(_) | At::Human(..) | At::Stopped) {
            return None;
        }
        if self.cancellable() {
            self.cancel().expect("a cancellable cast can be taken back");
            // That view is never sent: the end starts each screen over.
            self.screens = Default::default();
        }
        self.before_cast = None;
        on_board!(&mut self.board, b => vellum_engine::concede(&mut b.state, &self.table, &mut b.scratch, self.human));
        self.replay.log.push(Entry::Concede);
        if self.board.subgame_depth() > 0 {
            self.at = At::Playing;
            return Some(self.view());
        }
        // In a game of more than two, the human leaves it and the others play on (see
        // [CR 800.4a](https://yawgatog.com/resources/magic-rules/#R8004a)): "When a player
        // leaves the game, all objects ... owned by that player leave the game".
        let Some(outcome) = self.board.outcome() else {
            self.at = At::Playing;
            return Some(self.view());
        };
        self.at = At::Over {
            outcome,
            cause: Some(LossCause::Concede),
            hurt_by: None,
        };
        Some(self.view())
    }
}
