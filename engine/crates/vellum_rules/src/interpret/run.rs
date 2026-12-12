//! Carrying out effect data's instructions. [`Run`] holds one resolution's game and what it
//! keeps between instructions, [`Run::carry_out`] carries out one instruction, and
//! [`instructions`] is the table of every instruction's arm.
//!
//! Implements: CR 400.7j

use vellum_card::{Effect, Objects, Players};
use vellum_kernel::chosen::ChosenValue;
use vellum_kernel::reference::Permanents;

use crate::bitboard::Bitboard;
use crate::card::{Flow, Stop};
use crate::continuous::layers;
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::scene::{Outcome, Registers, Scene};
use crate::layout::{Layout, Queue, Table, TargetRow};
use crate::resolution::Resolution;
use crate::state::{
    AbilityRef, PendingTrigger, StackItem, State, TriggerInfo, TriggeredAbility, Zone, placed,
};

mod instructions;

use instructions::at_once;
pub(crate) use instructions::no_primitive;

/// One resolution of an ability written as data: the game, what is resolving in it, and
/// what it keeps between instructions.
pub struct Run<'c, 'a, L: Layout> {
    game: &'c mut Game<'a, L>,
    resolving: &'c mut Resolution<'a, L>,
    subject: PendingTrigger<L>,
    registers: Registers<L>,
}

impl<'c, 'a, L: Layout> Run<'c, 'a, L> {
    /// Begins resolving the ability `resolving` is of, in `game`.
    pub fn new(game: &'c mut Game<'a, L>, resolving: &'c mut Resolution<'a, L>) -> Self {
        let legal = resolving.legal.clone();
        let entry = &resolving.entry;
        let (ability, controller) = match entry.item {
            StackItem::Triggered { of, .. } => (of.ability, of.controller),
            StackItem::Activated { of, .. } => (TriggeredAbility::of(of.ability), of.controller),
            StackItem::Spell { controller, .. } => (TriggeredAbility::default(), controller.into()),
        };
        let subject = PendingTrigger {
            of: AbilityRef {
                source: entry.object(),
                card: entry.card(),
                face: entry.face(),
                ability,
                controller,
            },
            // An activated ability's subject carries what its cost took (`Scene::paid_object`).
            info: entry.info().copied().unwrap_or_else(|| TriggerInfo {
                object: entry.paid(),
                ..TriggerInfo::default()
            }),
            words: None,
            batch: Default::default(),
        };
        Run {
            game,
            resolving,
            subject,
            registers: Registers {
                legal,
                ..Registers::default()
            },
        }
    }

    /// The same run with `player` as "that player": the player a replacement of draws runs
    /// its instructions for, who would have drawn.
    pub(crate) fn for_player(mut self, player: Seat) -> Self {
        self.registers.that_player = Some(player);
        self
    }

    /// "You": the controller of the spell or ability.
    pub(crate) fn you(&self) -> Seat {
        self.subject.of.controller.seat()
    }

    /// The player performing the current instruction: "that player" inside
    /// [`Effect::ForEachPlayer`] or a draw replacement, and otherwise [`Run::you`]. An
    /// instruction that takes a card out of a shared library or graveyard names this player
    /// as its taker unless it names another.
    pub(crate) fn taker(&self) -> Seat {
        self.registers.that_player.unwrap_or_else(|| self.you())
    }

    /// The game the ability resolves in, to change.
    pub(crate) fn game(&mut self) -> &mut Game<'a, L> {
        &mut *self.game
    }

    /// The game and the resolution, for a library function that asks.
    pub(crate) fn resolving(&mut self) -> (&mut Game<'a, L>, &mut Resolution<'a, L>) {
        (&mut *self.game, &mut *self.resolving)
    }

    /// Keeps `value` as what this resolution chose, for the instructions after the one that
    /// chose it ([`vellum_card::Condition::HasChosenName`]).
    pub(crate) fn remember_chosen(&mut self, value: ChosenValue<L>) {
        self.registers.chosen = Some(value);
    }

    /// What is resolving, to read.
    pub(crate) fn resolution(&self) -> &Resolution<'a, L> {
        &*self.resolving
    }

    /// The state as it is now, to read.
    pub(crate) fn state(&self) -> &State<L> {
        self.game.state
    }

    /// The outcome of the instruction carried out last, for a keyword's instruction that
    /// ends by carrying out another.
    pub(in crate::interpret) fn outcome(&self) -> Outcome<L> {
        self.registers.outcome
    }

    /// Whether the outcome carried into this instruction came from a hidden pick.
    pub(crate) fn outcome_hidden(&self) -> bool {
        self.registers.outcome.hidden
    }

    /// A snapshot of the objects in game order, for instructions that act on each separately.
    pub(crate) fn in_game_order(
        &self,
        objects: Bitboard<L::Slot>,
    ) -> Result<L::Queue<L::Slot, 128>, Full> {
        self.game.state.in_game_order(self.game.table, objects)
    }

    /// What the ability's expressions are read against, as the game is now.
    pub fn scene(&self) -> Scene<'_, L> {
        let entry = &self.resolving.entry;
        Scene {
            s: self.game.state,
            t: self.game.table,
            subject: &self.subject,
            costs: match entry.item {
                StackItem::Spell { costs, .. } => Some(costs),
                StackItem::Activated { .. } | StackItem::Triggered { .. } => None,
            },
            x: entry.x,
            targets: entry.targets.as_slice(),
            registers: &self.registers,
            words: match entry.item {
                StackItem::Spell { .. } => crate::state::READ_NOW,
                StackItem::Activated { .. } | StackItem::Triggered { .. } => entry.words,
            },
            direct_words: self.resolving.direct_words,
        }
    }

    /// Carries out one instruction, or each of several in order
    /// ([CR 608.2c](https://yawgatog.com/resources/magic-rules/#R6082c)): "The controller of
    /// the spell or ability follows its instructions in the order written." The outcome is
    /// what the instruction after reads, and the events of an instruction that acts on
    /// several objects at once are kept together in the sink ([`at_once`]).
    pub fn carry_out(&mut self, effect: &'static Effect) -> Flow {
        // For the bar of a library entry: one hand-written scenario carries it out.
        crate::coverage::hit(effect);
        let together = self.game.sink.records() && at_once(effect);
        if together {
            self.game.sink.together();
        }
        let outcome = self.instruction(effect);
        if together {
            self.game.sink.apart();
        }
        self.registers.outcome = outcome?;
        Ok(())
    }

    /// Marks the instruction just carried out as done though it moved nothing, for what the
    /// player chose to do and an effect then replaced ([`vellum_card::Condition::Did`]).
    pub(crate) fn count_as_done(&mut self) {
        self.registers.outcome.did = true;
    }

    /// Carries out the effect an [`Effect::If`], [`Effect::May`] or [`Effect::Unless`] came
    /// to, whose outcome is then its own; one that came to nothing did nothing.
    pub(crate) fn carry_out_or_nothing(&mut self, effect: Option<&'static Effect>) -> Flow {
        let Some(effect) = effect else {
            self.registers.outcome = Outcome::NOTHING;
            return Ok(());
        };
        self.carry_out(effect)
    }

    /// Carries out `effect` as though the instruction before it had come to `before`, whose
    /// objects are then "those" in it: for an instruction that runs another on what it found.
    pub(crate) fn carry_out_after(&mut self, before: Outcome<L>, effect: &'static Effect) -> Flow {
        self.registers.outcome = before;
        self.carry_out(effect)
    }

    /// Carries out `effects` in order as though the instruction before the first had come to
    /// `before`, and comes to the outcome of the last, or to `before` with none: a results
    /// table's row run with the die's result ([`vellum_card::Effect::RollDie`]).
    pub(crate) fn carry_out_sequence_after(
        &mut self,
        before: Outcome<L>,
        effects: &'static [Effect],
    ) -> Result<Outcome<L>, Stop> {
        self.registers.outcome = before;
        for effect in effects {
            self.carry_out(effect)?;
        }
        Ok(self.registers.outcome)
    }

    /// Carries out `effect` for each of `players` in turn order (CR 101.4), each of them
    /// "that player" in it. Each begins from what the instruction before this one did, and
    /// the outcome is every player's together, as is who controlled what it moved.
    ///
    /// One action each of them takes is one event
    /// ([CR 101.4](https://yawgatog.com/resources/magic-rules/#R1014)): "If multiple
    /// players would make choices and/or take actions at the same time, the active player
    /// ... makes any choices required, then the next player in turn order ... Then the
    /// actions happen simultaneously." Its events are kept as one group, though the engine
    /// has each player act in turn. An effect of several steps is carried out whole for each
    /// player, so its events are grouped a step and a player at a time.
    pub(super) fn for_each_player(&mut self, players: Players, effect: &'static Effect) -> Flow {
        let together = self.game.sink.records() && at_once(effect);
        if together {
            self.game.sink.together();
        }
        let done = self.each_player_in_turn(players, effect);
        if together {
            self.game.sink.apart();
        }
        done
    }

    fn each_player_in_turn(&mut self, players: Players, effect: &'static Effect) -> Flow {
        let (before, outer) = (self.registers.outcome, self.registers.that_player);
        let mut together = Outcome::NOTHING;
        let mut controlled = self.registers.controlled.clone();
        for player in self.in_turn_order(players) {
            self.registers.that_player = Some(player);
            self.registers.outcome = before;
            self.carry_out(effect)?;
            together = together.with(self.registers.outcome)?;
            let theirs = &self.registers.controlled;
            controlled = Table::from_fn(|player| controlled[player] | theirs[player]);
        }
        self.registers.that_player = outer;
        self.registers.outcome = together;
        self.registers.controlled = controlled;
        Ok(())
    }

    /// Carries out `effect` once for each of `objects`, each of them [`Objects::Each`] in it:
    /// "For each of those cards, pay 4 life or put the card on top of your library." The
    /// objects are read once, as the instruction begins, and each turn at the effect begins
    /// from what the instruction before this one did, so [`Objects::Those`] in it is still
    /// that instruction's objects. The outcome is every turn's together. The instructions are
    /// followed in the order written for one object before the next object's turn
    /// (see [CR 608.2c](https://yawgatog.com/resources/magic-rules/#R6082c)): "The
    /// controller of the spell or ability follows its instructions in the order written."
    /// Nothing in the rules orders the objects, so they take their turns in the order the
    /// engine holds them.
    #[inline(never)]
    pub(super) fn for_each_object(&mut self, objects: Objects, effect: &'static Effect) -> Flow {
        let (before, outer) = (self.registers.outcome, self.registers.each);
        let mut left = self.scene().objects(objects);
        let mut together = Outcome::NOTHING;
        let mut controlled = self.registers.controlled.clone();
        let split = crate::zones::tokens::stack::is_non_uniform_body(effect);
        while let Some(object) = left.min(|slot| slot) {
            let each =
                if split && self.state().has_stacks() && self.state().multiplicity(object) > 1 {
                    crate::zones::tokens::stack::split_one(self.game.state, object)?
                } else {
                    left.remove(object);
                    object
                };
            self.registers.each = Some(each);
            self.registers.outcome = before;
            self.carry_out(effect)?;
            together = together.with(self.registers.outcome)?;
            let its = &self.registers.controlled;
            controlled = Table::from_fn(|player| controlled[player] | its[player]);
        }
        self.registers.each = outer;
        self.registers.outcome = together;
        self.registers.controlled = controlled;
        Ok(())
    }

    /// The players `players` names, in the order they act (CR 101.4).
    pub(crate) fn in_turn_order(
        &self,
        players: Players,
    ) -> impl Iterator<Item = Seat> + Clone + use<L> {
        let who = self.scene().players(players);
        self.game.state.players_in_turn_order(who)
    }

    /// The one player who makes a choice the effect offers `players`.
    pub(crate) fn one(&self, players: Players) -> Option<Seat> {
        self.in_turn_order(players).next()
    }

    /// The permanents among the objects `objects` names
    /// (see [CR 110.1](https://yawgatog.com/resources/magic-rules/#R1101)): "A permanent is a
    /// card or token on the battlefield."
    pub(crate) fn permanents(&self, objects: Objects) -> Permanents<L> {
        self.state().permanents_in(self.scene().objects(objects))
    }

    /// The objects `objects` names that are not in `zone` already.
    pub(crate) fn elsewhere_than(&self, objects: Objects, zone: Zone) -> Bitboard<L::Slot> {
        let s = &*self.game.state;
        (self.scene().objects(objects)).filter(|slot| s.object(slot).zone() != zone)
    }

    /// Notes who controls each of `leaving`, and what is known of the targets among them,
    /// before the effect moves them, for the instructions after (see CR 608.2h): "the effect
    /// uses the object's last known information."
    ///
    /// A controller is read through the layers, which an instruction before may have
    /// changed, so they are brought up to date first, as the move itself would.
    pub(crate) fn remember(&mut self, leaving: Bitboard<L::Slot>) -> Result<(), Full> {
        let game = &mut *self.game;
        layers::refresh(game.state, game.table, game.sink)?;
        let s = &*self.game.state;
        let taker = self.taker();
        self.registers.controlled = Table::from_fn(|player| {
            leaving.filter(|slot| s.controller_or_owner(slot).unwrap_or(taker).index() == player)
        });
        for (place, target) in placed(self.resolving.entry.targets.as_slice()) {
            let Some(object) = target.as_object().and_then(|object| s.current(object)) else {
                continue;
            };
            let object = object.reference();
            if self.registers.legal.contains(place) && leaving.contains(object.slot) {
                *self.registers.known.at_mut(place.index()) = self.scene().known(object.slot);
                self.registers.noted.insert(place);
            }
        }
        Ok(())
    }

    /// `objects` with the other cards of each merged or melded permanent among them: what an
    /// instruction that moves them finds once they have moved (see [CR 713.8c]): "If an effect
    /// can find the new object that a melded permanent becomes as it leaves the battlefield, it
    /// finds both cards." The same holds of a merged permanent (see [CR 731.3c]): "it finds all
    /// of those objects." Read before the move. One AND while no permanent is made of several
    /// cards.
    ///
    /// [CR 713.8c]: https://yawgatog.com/resources/magic-rules/#R7138c
    /// [CR 731.3c]: https://yawgatog.com/resources/magic-rules/#R7313c
    #[inline]
    pub(crate) fn with_piles(&self, objects: Bitboard<L::Slot>) -> Bitboard<L::Slot> {
        if self.game.state.has_piles() {
            self.with_piles_now(objects)
        } else {
            objects
        }
    }

    /// The rare path of [`Run::with_piles`], out of line.
    #[cold]
    #[inline(never)]
    fn with_piles_now(&self, objects: Bitboard<L::Slot>) -> Bitboard<L::Slot> {
        let s = &*self.game.state;
        objects.fold(objects, |found, slot| {
            if s.object(slot).on_battlefield() {
                s.pile(slot)
                    .fold(found, |found, card| found | Bitboard::single(card))
            } else {
                found
            }
        })
    }

    /// The outcome of an instruction that moved `permanents` off the battlefield: those that
    /// left it, as they are now, which later instructions of the same effect act on
    /// ([CR 400.7j](https://yawgatog.com/resources/magic-rules/#R4007j)): "If an effect
    /// causes an object to move to a public zone, other parts of that effect can find that
    /// object."
    pub(crate) fn left_the_battlefield(&self, permanents: Bitboard<L::Slot>) -> Outcome<L> {
        let s = &*self.game.state;
        // A card still under a merged or melded permanent that stayed has not moved.
        Outcome::acted_on(
            s,
            permanents
                .filter(|slot| !matches!(s.object(slot).zone(), Zone::Battlefield | Zone::Merged)),
        )
    }

    /// The outcome of an instruction that moved `objects` to `zone`: those that are there.
    pub(crate) fn now_in(&self, objects: Bitboard<L::Slot>, zone: Zone) -> Outcome<L> {
        let s = &*self.game.state;
        Outcome::acted_on(s, objects.filter(|slot| s.object(slot).zone() == zone))
    }
}
