//! Carrying out effect data's instructions. [`Run`] holds one resolution's game and what it
//! keeps between instructions. [`Run::carry_out`] takes apart the instructions that hold
//! others, and [`instructions`] is the table of the rest.
//!
//! Implements: CR 400.7j

use beryl_card::{Effect, Objects, Players};
use beryl_kernel::chosen::ChosenValue;
use beryl_kernel::reference::Permanents;

use crate::bitboard::Bitboard;
use crate::card::{Flow, Stop};
use crate::casting::payment;
use crate::continuous::layers;
use crate::fixed::Full;
use crate::game::{Game, restart};
use crate::ids::Seat;
use crate::interpret::choices;
use crate::interpret::scene::{Outcome, Registers, Scene};
use crate::layout::{Layout, Queue, Table};
use crate::resolution::Resolution;
use crate::state::{AbilityRef, PendingTrigger, StackItem, State, TriggeredAbility, Zone, placed};

mod instructions;

use instructions::at_once;
pub(crate) use instructions::no_primitive;

/// One resolution of an ability written as data: the game, what is resolving in it, and
/// what it keeps between instructions.
pub(crate) struct Run<'c, 'a, L: Layout> {
    game: &'c mut Game<'a, L>,
    resolving: &'c mut Resolution<'a, L>,
    subject: PendingTrigger<L>,
    registers: Registers<L>,
}

impl<'c, 'a, L: Layout> Run<'c, 'a, L> {
    /// Begins resolving the ability `resolving` is of, in `game`.
    pub(crate) fn new(game: &'c mut Game<'a, L>, resolving: &'c mut Resolution<'a, L>) -> Self {
        let legal = resolving.legal;
        let entry = &resolving.entry;
        let subject = PendingTrigger {
            of: AbilityRef {
                source: entry.object(),
                card: entry.card(),
                face: entry.face(),
                ability: TriggeredAbility::of(entry.ability().unwrap_or_default()),
                controller: entry.controller().into(),
            },
            info: entry.info().copied().unwrap_or_default(),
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
    /// chose it ([`beryl_card::Condition::HasChosenName`]).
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

    /// A snapshot of the objects in game order, for instructions that act on each separately.
    pub(crate) fn in_game_order(
        &self,
        objects: Bitboard<L::Slot>,
    ) -> Result<L::Queue<L::Slot, 128>, Full> {
        self.game.state.in_game_order(self.game.table, objects)
    }

    /// What the ability's expressions are read against, as the game is now.
    pub(crate) fn scene(&self) -> Scene<'_, L> {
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
        }
    }

    /// Carries out one instruction, or each of several in order
    /// ([CR 608.2c](https://yawgatog.com/resources/magic-rules/#R6082c)): "The controller of
    /// the spell or ability follows its instructions in the order written."
    #[expect(
        clippy::too_many_lines,
        reason = "dispatches each control-flow instruction and the leaf instructions"
    )]
    pub(crate) fn carry_out(&mut self, effect: &'static Effect) -> Flow {
        // For the bar of a library entry: one hand-written scenario carries it out.
        crate::coverage::hit(effect);
        self.registers.outcome = match *effect {
            Effect::Sequence(effects) => {
                for effect in effects {
                    self.carry_out(effect)?;
                }
                return Ok(());
            }
            // See CR 608.2h: "the answer is determined only once, when the effect is applied."
            Effect::If {
                condition,
                then,
                otherwise,
            } => {
                let branch = if self.scene().holds(&condition) {
                    Some(then)
                } else {
                    otherwise
                };
                return self.carry_out_or_nothing(branch);
            }
            // See CR 608.2d: "If an effect of a spell or ability offers any choices ..., the
            // player announces these while applying the effect."
            Effect::May { player, effect } => {
                return choices::may_instruction(self, player, effect);
            }
            Effect::Unless {
                effect,
                player,
                cost,
            } => return payment::unless_instruction(self, effect, player, cost),
            Effect::ForEachPlayer { players, effect } => {
                return self.for_each_player(players, effect);
            }
            Effect::RestartGame { filter } => return restart::instruction(self, filter),
            Effect::EndTurn => {
                let (game, resolving) = self.resolving();
                crate::turn::end_the_turn(game, resolving)?;
                return Err(Stop::EndTurn);
            }
            Effect::Choose { .. }
            | Effect::ChooseAtRandom(_)
            | Effect::LookAt { .. }
            | Effect::ChooseValue { .. }
            | Effect::Counter(_)
            | Effect::CounterInto { .. }
            | Effect::CopySpell { .. }
            | Effect::Destroy { .. }
            | Effect::Regenerate(_)
            | Effect::Tap(_)
            | Effect::Untap(_)
            | Effect::PhaseOut(_)
            | Effect::SetPrepared { .. }
            | Effect::Exile(_)
            | Effect::ExileUntilThisLeaves(_)
            | Effect::ExileLinked(_)
            | Effect::Sacrifice(_)
            | Effect::ReturnToHand(_)
            | Effect::PutIntoGraveyard(_)
            | Effect::ReturnToBattlefield(_)
            | Effect::PutOntoBattlefield(_)
            | Effect::ReturnTransformed(_)
            | Effect::Transform(_)
            | Effect::Meld(_)
            | Effect::Flip(_)
            | Effect::Reveal(_)
            | Effect::PutIntoLibrary { .. }
            | Effect::PutBack { .. }
            | Effect::PutAnyOnBottom { .. }
            | Effect::ShuffleInto { .. }
            | Effect::Dig { .. }
            | Effect::ExileUntil { .. }
            | Effect::Fateseal { .. }
            | Effect::Wish { .. }
            | Effect::Search { .. }
            | Effect::Draw { .. }
            | Effect::Discard { .. }
            | Effect::Mill { .. }
            | Effect::Scry { .. }
            | Effect::Explore(_)
            | Effect::ManifestDread(_)
            | Effect::Subgame
            | Effect::FlipCoin(_)
            | Effect::DealDamage { .. }
            | Effect::PreventDamage { .. }
            | Effect::GainLife { .. }
            | Effect::LoseLife { .. }
            | Effect::CreateTokens { .. }
            | Effect::CreateAttackingTokens { .. }
            | Effect::CreateCopies { .. }
            | Effect::BecomeCopy { .. }
            | Effect::Mutate(_)
            | Effect::AddCounters { .. }
            | Effect::RemoveCounters { .. }
            | Effect::RemoveAllCounters(_)
            | Effect::DoubleCounters { .. }
            | Effect::AddMana { .. }
            | Effect::AddManaOfKind { .. }
            | Effect::AddProduct { .. }
            | Effect::Modify { .. }
            | Effect::ChangeText { .. }
            | Effect::ExchangeControl(..)
            | Effect::Attach { .. }
            | Effect::ChangeRule { .. }
            | Effect::ChangeMana { .. }
            | Effect::GainFlashback(_)
            | Effect::PermitCast { .. }
            | Effect::MayCast { .. }
            | Effect::UntapUpTo { .. }
            | Effect::Delay { .. }
            | Effect::Reflexive { .. }
            | Effect::GetEmblem { .. }
            | Effect::WinGame(_)
            | Effect::LoseGame(_)
            | Effect::ControlPlayer(_)
            | Effect::AdditionalStep(_)
            | Effect::AdditionalPhases { .. }
            | Effect::ExtraTurn(..) => self.carry_out_instruction(effect)?,
        };
        Ok(())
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
    fn for_each_player(&mut self, players: Players, effect: &'static Effect) -> Flow {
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
            leaving.filter(|slot| {
                let controller = if s.has_owner(slot) {
                    s.controller(slot)
                } else {
                    taker
                };
                controller.index() == player
            })
        });
        for (place, target) in placed(self.resolving.entry.targets.as_slice()) {
            let Some(object) = target.as_object().and_then(|object| s.current(object)) else {
                continue;
            };
            let object = object.reference();
            if self.registers.legal.contains(place) && leaving.contains(object.slot) {
                self.registers.known[place.index()] = self.scene().known(object.slot);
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
            permanents
                .filter(|slot| !matches!(s.object(slot).zone(), Zone::Battlefield | Zone::Merged)),
        )
    }

    /// The outcome of an instruction that moved `objects` to `zone`: those that are there.
    pub(crate) fn now_in(&self, objects: Bitboard<L::Slot>, zone: Zone) -> Outcome<L> {
        let s = &*self.game.state;
        Outcome::acted_on(objects.filter(|slot| s.object(slot).zone() == zone))
    }
}
