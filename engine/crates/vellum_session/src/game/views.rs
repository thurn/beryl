//! Drawing the views of the game that the human and the agent's seat are shown.

use vellum_engine::event::{Event, Recipient, Tagged};
use vellum_engine::{Large, Outcome, Relayout, Seat, SlotId as _, Zone, observe, paused_events};

use crate::preview;
use crate::protocol::{
    LossReason, Moment, ObjectId, PlayerView, Status, ZoneName, heard,
    hold_back_activation_being_paid, last_loser, loss_reason, player_view, side,
};
use crate::script::Subject;

use super::{At, Boards, Game, Open, on_board};

impl Game {
    /// The human's view now, with the engine's events since the previous view. A view in a
    /// paused resolution shows its body done up to its question (§7.3), so it reports the
    /// events of that, once: the card a loot draws comes into the hand before the discard is
    /// asked, not after. The body executes them again whenever it runs on, after an answer,
    /// and those repeats go unreported.
    pub(super) fn view(&mut self) -> PlayerView {
        let (fresh, paused) = self.unreported_events();
        self.note_hurt(&fresh);
        self.note_exiled(&fresh);
        // The loser's cause, from the event that ended the game.
        if let At::Over {
            outcome: Outcome::Win(winner),
            cause: None,
            ..
        } = self.at
        {
            let loser = on_board!(&mut self.board, b => {
                last_loser(observe(&b.state, &self.table, &mut b.scratch, self.human), winner)
            });
            let found = fresh.iter().find_map(|e| match e.event {
                Event::Lose { player, cause } if player == loser => Some(cause),
                _ => None,
            });
            if let At::Over { cause, hurt_by, .. } = &mut self.at {
                *cause = found;
                *hurt_by = self.hurt_by[loser.index()];
            }
        }
        self.combos.show_told();
        self.said = self.names.follow(&fresh);
        self.events = fresh;
        self.revealed = std::mem::take(&mut self.pending_revealed);
        self.paused = paused;
        self.draw()
    }

    /// Keeps, for each player, what dealt the damage that last lowered their life in `events`,
    /// which names the culprit should they lose by it.
    fn note_hurt(&mut self, events: &[Tagged<Large>]) {
        for e in events {
            match e.event {
                Event::Damage {
                    source,
                    to: Recipient::Player(player),
                    ..
                } => self.hurt_by[player.index()] = Some(source),
                Event::LifeLoss { player, .. } => self.hurt_by[player.index()] = None,
                Event::LeftGame { player, cause } => {
                    self.departed[player.index()] = Some(loss_reason(&cause));
                }
                _ => {}
            }
        }
    }

    /// Keeps which cards entered exile during the current turn, for the inspector.
    fn note_exiled(&mut self, events: &[Tagged<Large>]) {
        let current_turn = on_board!(&self.board, b => b.state.turn().number());
        if self.exiled_this_turn.0 == 0 {
            self.exiled_this_turn.0 = current_turn;
        }
        for e in events {
            match e.event {
                Event::StepBegins { turn, .. } if turn != self.exiled_this_turn.0 => {
                    self.exiled_this_turn.0 = turn;
                    self.exiled_this_turn.1.clear();
                }
                Event::ZoneChange {
                    object, from, to, ..
                } => {
                    let id = ObjectId(object.slot.num());
                    if to == Zone::Exile {
                        if !self.exiled_this_turn.1.contains(&id) {
                            self.exiled_this_turn.1.push(id);
                        }
                    } else if from == Zone::Exile {
                        self.exiled_this_turn.1.retain(|&s| s != id);
                    }
                }
                _ => {}
            }
        }
        if self.exiled_this_turn.0 != current_turn {
            self.exiled_this_turn.0 = current_turn;
            self.exiled_this_turn.1.clear();
        }
    }

    /// Drops the engine's events since the last view, as a replay does where live play drew a
    /// view, still noting what hurt each player ([`Game::note_hurt`]): a game replayed to its
    /// end names the culprit of its loss as live play did.
    ///
    /// It keeps the paused resolution's events as [`Game::view`] does, so that the next view
    /// drawn leaves out their repeats as live play did. Otherwise a replay that skipped the
    /// view of a "you may reveal it" question, asked after a look at the top card of a library,
    /// reported that look again in the view after the answer.
    pub(super) fn skip_events(&mut self) {
        let (events, paused) = self.unreported_events();
        self.combos.show_told();
        self.paused = paused;
        self.pending_revealed.clear();
        self.note_hurt(&events);
        self.note_exiled(&events);
    }

    /// The engine's events since the last view that it has not reported yet, and the events
    /// of the paused resolution's body up to its question, if one is paused. A view in a paused
    /// resolution reports that body's events once (§7.3); the body executes them again
    /// whenever it runs on after an answer, and those repeats are left out.
    fn unreported_events(&mut self) -> (Vec<Tagged<Large>>, Vec<Tagged<Large>>) {
        let mut fresh = self.fresh_events();
        let seen = self.paused.len();
        if seen > 0
            && let Some(at) = fresh.windows(seen).position(|w| w == self.paused)
        {
            fresh.drain(at..at + seen);
        }
        let paused: Vec<Tagged<Large>> = on_board!(&mut self.board, b => {
            paused_events(&b.state, &self.table, &mut b.scratch)
                .iter()
                .map(Relayout::relayout)
                .collect()
        });
        fresh.extend_from_slice(
            paused
                .strip_prefix(self.paused.as_slice())
                .unwrap_or(&paused),
        );
        (fresh, paused)
    }

    /// Starts a new screen and forgets stack names and damage from the old game at a restart.
    fn fresh_events(&mut self) -> Vec<Tagged<Large>> {
        // A combo's run held back the events of its first iteration, and of the rest those
        // that end a game.
        let mut events = std::mem::take(&mut self.combos.held);
        events.extend(self.board.drain_events());
        if let Some(restart) = events
            .iter()
            .rposition(|e| matches!(e.event, Event::GameRestarted))
        {
            events.drain(..=restart);
            self.names.forget_stack();
            self.paused.clear();
            self.pending_revealed.clear();
            self.revealed.clear();
            self.hurt_by = Default::default();
            self.departed = Default::default();
            self.exiled_this_turn = (0, Vec::new());
            self.before_cast = None;
            self.passing = None;
            self.run = None;
            for screen in &mut self.screens {
                screen.forget();
            }
        }
        events
    }

    /// The human's view now, with the events of the latest view.
    pub(super) fn draw(&mut self) -> PlayerView {
        let mut view = self.draw_for(self.human);
        self.passes_on = self.pass_on_target();
        if let Status::Deciding { decision } = &mut view.status {
            decision.combos = self.combo_offers(decision.id);
        }
        self.tell_loop(&mut view);
        view
    }

    pub(super) fn draw_for(&mut self, viewer: Seat) -> PlayerView {
        // A paused resolution's entry is still on top of the committed stack; the position
        // replayed to its question has taken it off.
        let mut committed = self.board.stack();
        let resolving = self.board.resolving().then(|| committed.pop()).flatten();
        // Its place among the stack's entries, which it keeps until its resolution ends
        // (`StackIx`).
        let place = resolving.as_ref().map(|_| committed.len());
        let reviewing = self.reviewing();
        let cancellable = self.cancellable();
        let (mut view, heard) = on_board!(&mut self.board, b => {
            // The session's decision, stack entry and events, in the game's layout.
            let decision = match &self.at {
                At::Agent(d) | At::Human(_, Open::Decision(d)) => Some(d.relayout()),
                _ => None,
            };
            let resolving = resolving.as_ref().map(Relayout::relayout);
            let events: Vec<Event<_>> = self.events.iter().map(|e| e.event.relayout()).collect();
            let moment = match (&self.at, &decision) {
                (At::Playing, _) => Moment::Playing,
                (At::Human(id, Open::Decision(_)), Some(d)) if d.decider == viewer => {
                    Moment::Deciding(*id, d, resolving.as_ref())
                }
                (At::Human(id, Open::Halt), _) if viewer == self.human => Moment::Halted(*id),
                (At::Agent(_) | At::Human(..), _) => Moment::Thinking {
                    resolving: resolving.as_ref(),
                    decision: decision.as_ref(),
                },
                (
                    At::Over {
                        outcome,
                        cause,
                        hurt_by,
                    },
                    _,
                ) => Moment::Over {
                    outcome: *outcome,
                    cause: cause.as_ref().map(Relayout::relayout),
                    hurt_by: hurt_by.as_ref().map(Relayout::relayout),
                },
                (At::Stopped, _) => Moment::Stopped,
            };
            // Rooted at the committed state, whose paused resolution says which cards hidden
            // picks have picked (`ObjectView::hidden_pick`).
            let obs = observe(&b.state, &self.table, &mut b.scratch, viewer);
            let shown = obs.shown();
            let mut view = player_view(&self.table, obs, moment, self.stops, &events);
            view.turn.flip_winner = self.flip_winner.map(|p| side(obs, p));
            // Each player who left the game, with why: a game rebuilt from a turn's board
            // has no record of the events of one who left before that turn.
            let players = shown.players();
            for seat in shown.seated().in_seat_order().filter(|&p| !players.contains(p)) {
                view.players.at_mut(side(obs, seat)).left =
                    Some(self.departed[seat.index()].unwrap_or(LossReason::Effect));
            }
            if self.exiled_this_turn.0 == view.turn.number && !self.exiled_this_turn.1.is_empty() {
                for object in &mut view.objects {
                    if object.zone == ZoneName::Exile
                        && object.name.is_some()
                        && self.exiled_this_turn.1.contains(&object.slot)
                    {
                        object.entered_exile_this_turn = true;
                    }
                }
            }
            // The stack as the engine's events name it: what the position shows, and the
            // resolving entry where it was.
            let below = place.unwrap_or(shown.stack().len()).min(shown.stack().len());
            let (under, over) = shown.stack().split_at(below);
            self.names.agree(under.iter().chain(&resolving).chain(over));
            let mut names: Vec<Subject> = self.names.stack().to_vec();
            if place.is_some() {
                let asking = names.remove(below);
                names.push(asking);
            }
            let held = view.stack.len();
            hold_back_activation_being_paid(&mut view, shown);
            if view.stack.len() < held {
                names.remove(view.stack.len());
            }
            let mut heard = heard(&self.table, obs, &events, &self.said, names);
            heard.revealed.extend(self.revealed.iter().cloned());
            if let Some(d) = &decision
                && d.decider == viewer
            {
                preview::add_previews(&mut view, &b.state, &self.table, d);
            }
            if let Status::Deciding { decision } = &mut view.status {
                decision.cancellable = cancellable;
                if reviewing {
                    decision.pass_on = None;
                }
            }
            let asked = decision.as_ref().filter(|d| d.decider == viewer);
            super::prompts::hold(&mut self.prompt, &mut view, &b.state, shown, &self.table, asked);
            (view, heard)
        });
        if let Status::Deciding { decision } = &mut view.status {
            decision.undo = if self.undoable() {
                u16::try_from(self.undo.len()).unwrap_or(u16::MAX)
            } else {
                0
            };
            decision.undo_depth = u32::try_from(self.undo_depth()).unwrap_or(u32::MAX);
        }
        self.printings.show(&mut view);
        view.script = Some(self.screens[viewer.index()].script(&view, &heard));
        view
    }
}
