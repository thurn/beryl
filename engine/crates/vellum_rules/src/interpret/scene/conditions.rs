//! Whether a condition of a card's ability holds in the current scene, under the rules the
//! parent declares.
//!
//! Implements: none. Reads conditions under the rules the modules they cite declare.

use vellum_card::{ColorWords, Condition, Filter, Objects, Players};
use vellum_kernel::Number as _;
use vellum_kernel::memos::ObjectMarks;

use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{Count, State, Tracker, TurnFlag};

use super::Scene;

impl<L: Layout> Scene<'_, L> {
    /// Echo's "if this permanent came under your control since the beginning of your last
    /// upkeep" (see CR 702.30a), a mark kept in a game with a card that has echo.
    fn echo_due(&self) -> bool {
        let objects = self.objects(Objects::This);
        !objects.is_empty()
            && objects.all(|slot| self.s.marks(slot).contains(ObjectMarks::ECHO_DUE))
    }

    /// Whether `condition` holds.
    pub(crate) fn holds(&self, condition: &Condition) -> bool {
        self.try_holds(condition).unwrap_or(false)
    }

    /// Reads a resolving condition, where an unrepresentable quantity stalls the layout.
    #[allow(clippy::too_many_lines, reason = "one arm for each kind of condition")]
    pub(crate) fn try_holds(&self, condition: &Condition) -> Result<bool, Full> {
        Ok(match *condition {
            Condition::AbilityNotUsedThisTurn => self
                .source()
                .zip(self.subject.of.ability.face_ability())
                .is_none_or(|(source, ability)| {
                    !self.s.ability_used_this_turn(source.slot, ability.number())
                }),
            // A coin flip did something when its player won it (`coins::instruction`).
            Condition::Did | Condition::WonFlip | Condition::WonClash => self.registers.outcome.did,
            Condition::Paid(kind) => self.paid(kind),
            // See CR 732.1: the game has day or night, or neither.
            Condition::ItIs(time) => self.s.day_night() == crate::turn::day_night::of_time(time),
            Condition::SpentMana(cost) => self.spent_mana(cost),
            // Each side is never less than zero (CR 107.1b).
            Condition::Compare(left, comparison, right) => {
                comparison.holds_wide(self.value(left)?.max(0), self.value(right)?.max(0))
            }
            Condition::Token(names) => self.is_a_token(names),
            Condition::WasControlledBy(names, players) => self.was_controlled_by(names, players),
            // "If it's on the battlefield": of the ability's source, still the object it was
            // (see CR 400.7).
            Condition::OnBattlefield(names) => {
                let objects = self.objects(names);
                !objects.is_empty() && objects.all(|slot| self.s.object(slot).on_battlefield())
            }
            // "If you cast it": a permanent remembers it was a spell its controller cast, in
            // a game with a card that asks (`vellum_kernel`'s `Capability::RemembersCast`).
            Condition::Cast(names) => {
                let objects = self.objects(names);
                !objects.is_empty() && objects.all(|slot| self.s.was_cast(slot))
            }
            Condition::EchoDue => self.echo_due(),
            // A permanent stays monstrous until it leaves the battlefield (see CR 701.37b).
            Condition::Monstrous(names) => {
                let objects = self.objects(names);
                !objects.is_empty() && objects.all(|slot| self.s.is_monstrous(slot))
            }
            // A permanent stays renowned until it leaves the battlefield (see CR 702.112b).
            Condition::Renowned(names) => {
                let objects = self.objects(names);
                !objects.is_empty()
                    && objects.all(|slot| self.s.marks(slot).contains(ObjectMarks::RENOWNED))
            }
            // See CR 702.95e: paired while both are creatures one player controls.
            Condition::Paired(names) => {
                let objects = self.objects(names);
                !objects.is_empty() && objects.all(|slot| self.s.paired_with(slot).is_some())
            }
            // See CR 608.2h: a source that has left the battlefield is asked whether it was
            // saddled from the row kept as it left (`look_back::keep_saddled_sources`), and one
            // with no row was not.
            Condition::Is(
                Objects::This,
                filter @ (Filter::Saddled | Filter::Not(&Filter::Saddled)),
            ) if self.source().is_none() => {
                let saddled = (self.subject.of.source)
                    .and_then(|source| self.s.last_known(source))
                    .is_some_and(vellum_kernel::state::LastKnown::is_saddled);
                saddled == (filter == Filter::Saddled)
            }
            Condition::Is(names, filter) => {
                // What a target was is not kept once the effect has moved it (`Known` holds
                // no characteristics), so "if it was a [filter]" cannot be asked of one: a
                // definition that would is refused as it compiles (`vellum_card`'s
                // `Malformed::LastKnown`).
                debug_assert!(
                    self.moved(names).next().is_none(),
                    "the last known characteristics of a target the effect moved"
                );
                let objects = self.objects(names);
                !objects.is_empty() && self.passing(objects, filter) == objects
            }
            // A permanent is tracked from the turn it enters to that turn's end, in a game
            // with a card that asks (`vellum_kernel`'s `Capability::EnteredThisTurn`).
            Condition::EnteredThisTurn(names) => {
                let objects = self.objects(names);
                !objects.is_empty()
                    && objects.all(|slot| self.s.tracked(Tracker::EnteredThisTurn, slot))
            }
            // See CR 504.1: whether each of the players has drawn a card in their own draw step
            // this turn, counted in a game with a card that asks
            // (`vellum_kernel`'s `Capability::DrewInDrawStep`).
            Condition::DrewInDrawStep(players) => {
                let who = self.players(players);
                let mut each = who.in_seat_order().peekable();
                each.peek().is_some()
                    && each.all(|p| !self.s.counted(Count::DrewInDrawStep, p).is_zero())
            }
            // See CR 102.1: whether the active player is one of `players`.
            Condition::TurnOf(players) => self.players(players).contains(self.s.turn().active()),
            // See CR 103.1: "The player chosen to take the first turn is the starting player."
            Condition::StartingPlayer(players) => self
                .players(players)
                .contains(self.s.turn().starting_player()),
            // See CR 726.3: whether each of the players holds the designation.
            Condition::Holds(players, designation) => {
                crate::game::designations::hold(self.s, self.players(players), designation)
            }
            // See CR 701.54c: the Ring emblem's level counts the temptations up to four.
            Condition::RingTempted { players, at_least } => {
                self.every(players, |s, p| s.ring_level(self.t, p) >= at_least)
            }
            // See CR 309.7: whether each of the players has completed a dungeon.
            Condition::CompletedDungeon(players) => {
                crate::game::dungeon::completed(self.s, self.players(players))
            }
            Condition::CompletedDungeonNamed(players, name) => {
                self.t.dungeon_named(name).is_some_and(|dungeon| {
                    self.every(players, |s, p| s.dungeon_place(p).has_completed(dungeon))
                })
            }
            // See CR 508.4: whether each of the players declared at least one creature as an
            // attacker this turn, counted in a game with a card that asks
            // (`vellum_kernel`'s `Capability::AttackersDeclared`).
            Condition::AttackedThisTurn(players) => self.every(players, |s, p| {
                !s.counted(Count::AttackersDeclared, p).is_zero()
            }),
            // See CR 119.3: whether each player gained or lost life this turn, tracked in a
            // game with a card that asks (`Capability::LifeGained` or `Capability::LifeLost`).
            Condition::GainedLifeThisTurn(players) => {
                self.every(players, |s, p| s.turn_flagged(TurnFlag::LifeGained, p))
            }
            Condition::LostLifeThisTurn(players) => {
                self.every(players, |s, p| !s.counted(Count::LifeLost, p).is_zero())
            }
            // See CR 702.54a (`combat::damage`'s note of damage dealt to a player): whether any of
            // the players was dealt damage this turn, noted in a game with a card that asks
            // (`Capability::DealtDamageThisTurn`).
            Condition::DealtDamageThisTurn(players) => self
                .players(players)
                .any(|p| self.s.turn_flagged(TurnFlag::DealtDamage, p)),
            // See CR 603.6c: whether a permanent each of the players controlled left the
            // battlefield this turn, noted in a game with a card that asks
            // (`vellum_kernel`'s `Capability::LeftBattlefield`).
            Condition::CastSpellOfColor(players, colors) => {
                let colors = ColorWords::new(colors).read(&self.words());
                self.players(players)
                    .any(|p| self.s.colors_cast(p).intersects(colors))
            }
            Condition::PermanentLeftBattlefield(players) => {
                self.every(players, |s, p| s.turn_flagged(TurnFlag::LeftBattlefield, p))
            }
            // See CR 701.42a (`actions::meld`).
            Condition::MeldPair(partner) => self.meld_pair(partner).is_some(),
            Condition::HasChosenName(names) => self.has_chosen_name(names),
            Condition::Not(condition) => !self.try_holds(condition)?,
            Condition::All(conditions) => {
                for condition in conditions {
                    if !self.try_holds(condition)? {
                        return Ok(false);
                    }
                }
                true
            }
            Condition::Any(conditions) => {
                for condition in conditions {
                    if self.try_holds(condition)? {
                        return Ok(true);
                    }
                }
                false
            }
        })
    }

    /// Whether there is such a player and `test` holds of every one.
    fn every(&self, players: Players, test: impl Fn(&State<L>, Seat) -> bool) -> bool {
        let who = self.players(players);
        let mut each = who.in_seat_order().peekable();
        each.peek().is_some() && each.all(|p| test(self.s, p))
    }

    /// Whether there is an object `names` names and every one is a token. The ability's own
    /// source that has left the battlefield is read as it last was there, from the last-known
    /// information an ability that triggered on its leaving kept ([`State::last_known`])
    /// (see [CR 603.10a](https://yawgatog.com/resources/magic-rules/#R60310a)): "Some zone-change
    /// triggers look back in time."
    /// "If you controlled it": an object the resolution moved is read from what it knew of it
    /// as it left (see CR 608.2h), and one still where it was by who controls it now.
    fn was_controlled_by(&self, names: Objects, players: &Players) -> bool {
        let who = self.players(*players);
        let mut moved = self.moved(names).peekable();
        if moved.peek().is_some() {
            return moved.all(|known| who.contains(known.controller));
        }
        let objects = self.objects(names);
        !objects.is_empty() && objects.all(|slot| who.contains(self.s.controller(slot)))
    }

    fn is_a_token(&self, names: Objects) -> bool {
        let objects = self.objects(names);
        if objects.is_empty() && names == Objects::This {
            let source = self.subject.of.source;
            return source
                .and_then(|r| self.s.last_known(r))
                .is_some_and(vellum_kernel::state::LastKnown::is_token);
        }
        !objects.is_empty() && objects.all(|slot| self.s.object(slot).is_token())
    }
}
