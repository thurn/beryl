//! Evaluating the amount a card's effect asks for in the current scene, under the rules the
//! parent declares, and a player's devotion.
//!
//! Implements: CR 700.5

use vellum_card::mana::devotion_symbols;
use vellum_card::{Amount, Colors, CounterKind, Objects, Players, Types};
use vellum_kernel::Number as _;

use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{AbilityRef, Count, PendingTrigger};

use super::{Known, Scene, party};

impl<L: Layout> Scene<'_, L> {
    /// Whether at least the colored and total mana in `cost` was spent to cast this spell or
    /// the spell that became this permanent ([`vellum_card::Condition::SpentMana`]). Checked at
    /// trigger time and on resolution (see CR 603.4); if the permanent left the battlefield
    /// after triggering (such as an evoked creature sacrificed first), what was spent never
    /// changes.
    #[cold]
    #[inline(never)]
    pub(super) fn spent_mana(&self, cost: vellum_card::ManaCost) -> bool {
        let Some(r) = self.subject.of.source else {
            return false;
        };
        if !self.s.is_current(r) {
            return self.costs.is_none();
        }
        let total = self.s.mana_spent(r.slot);
        if u64::from(total) < cost.total(0) {
            return false;
        }
        for &color in &vellum_card::ManaColor::ALL {
            let need = u32::from(cost.symbols[color.index()]);
            if need > 0 && self.s.color_spent(r.slot, color) < need {
                return false;
            }
        }
        if !cost.hybrid.is_empty() {
            let spent = vellum_card::ManaColor::ALL.map(|color| self.s.color_spent(r.slot, color));
            return crate::casting::spent_pays(cost, spent);
        }
        true
    }

    /// Count of objects from `Those` controlled by `players` as the instruction set out (CR 608.2h).
    fn those_of(&self, players: Players) -> i64 {
        let (who, those) = (self.players(players), self.registers.outcome.objects);
        let theirs = |player: Seat| self.registers.controlled[player.index()] & those;
        who.in_seat_order().fold(0i64, |acc, player| {
            let count = i64::try_from(self.s.count_objects(theirs(player))).unwrap_or(i64::MAX);
            acc.saturating_add(count)
        })
    }

    /// The total of `of` over the objects `objects` names, the targets the effect has moved
    /// among them (CR 608.2h).
    fn total(
        &self,
        objects: Objects,
        of: impl Fn(&Self, L::Slot) -> i64,
        known: impl Fn(&Known<L>) -> i64,
    ) -> i64 {
        let slots = self.objects(objects);
        let here: i64 = if self.s.has_stacks() {
            slots.fold(0i64, |acc, slot| {
                let mult = i64::try_from(self.s.multiplicity(slot)).unwrap_or(i64::MAX);
                acc.saturating_add(of(self, slot).saturating_mul(mult))
            })
        } else {
            slots.sum(|slot| of(self, slot))
        };
        here.saturating_add(self.moved(objects).map(known).sum::<i64>())
    }

    /// The value of `amount` read with `player` in the place of "you" ([`Amount::Most`]):
    /// against this scene, as that player's.
    fn value_for(&self, player: Seat, amount: Amount) -> Result<i64, Full> {
        self.as_player(player, |theirs| theirs.value(amount))
    }

    /// The greatest or least (`pick`) value of `amount` among `players`, each read in the
    /// place of "you" ([`Amount::Most`], [`Amount::Fewest`]). Zero with no such player.
    fn extreme(
        &self,
        players: Players,
        amount: Amount,
        pick: fn(i64, i64) -> i64,
    ) -> Result<i64, Full> {
        let mut each = self.players(players).in_seat_order();
        let Some(first) = each.next() else {
            return Ok(0);
        };
        each.try_fold(self.value_for(first, amount)?, |best, player| {
            Ok(pick(best, self.value_for(player, amount)?))
        })
    }

    /// What `read` makes of this scene with `player` in the place of "you".
    fn as_player<R>(&self, player: Seat, read: impl FnOnce(&Scene<'_, L>) -> R) -> R {
        let subject = PendingTrigger {
            of: AbilityRef {
                controller: player.into(),
                ..self.subject.of
            },
            ..*self.subject
        };
        let theirs = Scene {
            s: self.s,
            t: self.t,
            subject: &subject,
            costs: self.costs,
            x: self.x,
            targets: self.targets,
            registers: self.registers,
            words: self.words,
            direct_words: self.direct_words,
        };
        read(&theirs)
    }

    /// The value of `amount` before it is used, which may be below zero.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn value(&self, amount: Amount) -> Result<i64, Full> {
        Ok(match amount {
            Amount::Fixed(n) => i64::from(n),
            Amount::X => vellum_kernel::Number::to_i64(self.x),
            Amount::ThatMany => self.registers.outcome.number.to_i64(),
            // CR 608.2h: settled once, as the effect that made the delayed ability was
            // applied.
            // What a delayed trigger carries, or what a "when you cast" ability kept as it
            // triggered (`trigger::fires`), which the card table allows in no other ability.
            Amount::Carried | Amount::SpellsCastBefore | Amount::TimesReplicated => {
                self.subject.info.amount.to_i64()
            }
            // The times the source, a spell or the permanent it became, was kicked: what it
            // remembers of its multikicker payments (see CR 702.33c), 0 once it is a new object.
            Amount::TimesKicked => self
                .source()
                .map_or(0, |spell| self.s.times_kicked(spell.slot).to_i64()),
            // The colors of mana spent to cast this spell, which it remembers on the stack
            // while it resolves; a copy remembers none, and an ability is no spell.
            Amount::ColorsSpent => match self.source() {
                Some(spell) => self.s.colors_spent(spell.slot).count_ones().into(),
                None => 0,
            },
            // The total amount of mana spent to cast each spell (or the spell that became
            // each permanent); 0 for copies or spells cast without spending mana.
            // See CR 702.82b: "“It devoured” means “sacrificed as a result of its devour
            // ability as it entered the battlefield.”" The permanent remembers the number.
            Amount::Devoured(objects) => self.total(
                objects,
                |scene, slot| scene.s.devoured_of(slot).to_i64(),
                |_| 0,
            ),
            Amount::ManaSpent(objects) => self.total(
                objects,
                |scene, slot| i64::from(scene.s.mana_spent(slot)),
                |_| 0,
            ),
            // Of those the instruction acted on, the ones each of the players controlled
            // as it set out to (CR 608.2h).
            Amount::ThoseOf(players) => self.those_of(players),
            Amount::Count(objects) => self.s.count_objects(self.objects(*objects)).to_i64(),
            Amount::Times(n, amount) => self
                .value(*amount)?
                .checked_mul(n.into())
                .ok_or(Full::here())?,
            Amount::Plus(n, amount) => self
                .value(*amount)?
                .checked_add(n.into())
                .ok_or(Full::here())?,
            // [CR 107.1a](https://yawgatog.com/resources/magic-rules/#R1071a): "If a spell
            // or ability could generate a fractional number, the spell or ability will tell
            // you whether to round up or down."
            Amount::DividedBy { of, by } => self.value(*of)?.max(0) / i64::from(by),
            Amount::Half { of, round_up } => round_half(self.value(*of)?, round_up),
            // See CR 300.1: each card type once, among the cards: a token is none (see CR 108.2).
            // A union of types, the same in any order the cards are read.
            Amount::CardTypesAmong(objects) => {
                let types = self
                    .objects(*objects)
                    .filter(|slot| !self.s.object(slot).is_token())
                    .fold(Types::NONE, |types, slot| {
                        types.union(self.s.types(self.t, slot))
                    });
                types.0.count_ones().into()
            }
            Amount::DifferentPowers(objects) => {
                let powers = party::different_powers::<L, _>(self.objects(*objects), |slot| {
                    self.s.power(self.t, slot)
                });
                i64::try_from(powers).unwrap_or(i64::MAX)
            }
            Amount::Party(players) => (self.players(players).in_seat_order())
                .map(|player| i64::from(party::party_size(self.s, self.t, player)))
                .sum(),
            Amount::PlayerCounters(players, kind) => self.player_counter_total(players, kind),
            // See CR 119.1: a player's life total, which may be below zero.
            Amount::Life(players) => {
                let life = |p| self.s.player(p).life().to_i64();
                self.players(players).in_seat_order().map(life).sum()
            }
            Amount::SpellsCastThisGame(players) => self.spells_cast_this_game(players),
            // No speed is 0 (see CR 702.179f).
            Amount::Speed(players) => self
                .players(players)
                .in_seat_order()
                .map(|player| i64::from(self.s.speed(player)))
                .sum(),
            // Counted for each player this turn, in a game with a card that reads the count
            // (`vellum_kernel`'s `Capability::SpellsCast` and `Capability::CardsDrawn`).
            Amount::SpellsCast(players) => self.counted(players, Count::SpellsCast),
            Amount::CardsDrawn(players) => self.counted(players, Count::CardsDrawn),
            Amount::Most(players, amount) => self.extreme(players, *amount, i64::max)?,
            // The mirror of `Amount::Most`: the fewest any of the players has.
            Amount::Fewest(players, amount) => self.extreme(players, *amount, i64::min)?,
            // The players the condition holds for, each read as "you", as `Amount::Most` reads
            // its amount.
            Amount::PlayersWho(players, condition) => {
                let mut n = 0;
                for player in self.players(players).in_seat_order() {
                    if self.as_player(player, |theirs| theirs.try_holds(condition))? {
                        n += 1;
                    }
                }
                n
            }
            Amount::Devotion { players, colors } => self.devotion(players, colors),
            Amount::If { .. } => self.value_if(amount)?,
            // See CR 608.2h: "if it’s no longer in that zone ... the effect uses the object’s
            // last known information." The object an ability triggered on that has left, as
            // evolve's entering creature, is read from the row kept as it left.
            Amount::Power(Objects::TriggeredOn) if self.triggered_on().is_none() => {
                self.departed_triggered_on(|row| row.derived.power.to_i64())
            }
            Amount::Toughness(Objects::TriggeredOn) if self.triggered_on().is_none() => {
                self.departed_triggered_on(|row| row.derived.toughness.to_i64())
            }
            // See CR 608.2h: "if it’s no longer in that zone ... the effect uses the object’s
            // last known information." What a cost took and has since left, as a sacrificed
            // creature, is read from the row kept as it left.
            Amount::Power(Objects::Paid(_)) if self.paid_gone() => {
                self.departed_paid(|row| row.derived.power.to_i64())
            }
            Amount::Toughness(Objects::Paid(_)) if self.paid_gone() => {
                self.departed_paid(|row| row.derived.toughness.to_i64())
            }
            Amount::ManaValue(Objects::Paid(_)) if self.paid_gone() => {
                self.departed_paid(|row| known_mana_value(self.t, row))
            }
            Amount::Power(objects) => self.total(
                objects,
                |scene, slot| scene.s.power(scene.t, slot).to_i64(),
                |known| known.power.to_i64(),
            ),
            Amount::Toughness(objects) => self.total(
                objects,
                |scene, slot| scene.s.toughness(scene.t, slot).to_i64(),
                |known| known.toughness.to_i64(),
            ),
            // See CR 608.2h: "if it’s no longer in that zone ... the effect uses the
            // object’s last known information." The original spell's chosen face and X
            // survive when an ability still needs them after it has left the stack.
            Amount::ManaValue(Objects::This) if self.objects(Objects::This).is_empty() => self
                .subject
                .of
                .source
                .and_then(|source| self.s.departed_spell(source))
                .map_or(0, |spell| {
                    i64::try_from(vellum_kernel::query::spell_mana_value(self.t, &spell.entry))
                        .unwrap_or(i64::MAX)
                }),
            Amount::ManaValue(objects) => self.total(
                objects,
                |scene, slot| i64::try_from(scene.s.mana_value(scene.t, slot)).unwrap_or(i64::MAX),
                |known| i64::from(known.mana_value),
            ),
            // See CR 603.10a: "Some zone-change triggers look back in time. These are
            // leaves-the-battlefield abilities". The counters of a source that has left the
            // battlefield are those it had as it last existed there, which an ability that
            // triggered on its leaving kept: persist's "if it had no -1/-1 counters on it"
            // as it resolves, and modular's count.
            // A source still on the battlefield is counted where it is. A departed one counts
            // zero there, so only a count of zero looks for its row.
            Amount::Counters(objects, kind) => match self.total(
                objects,
                |scene, slot| scene.s.counters_of(slot, kind).to_i64(),
                |known| known.counters.get(kind).to_i64(),
            ) {
                0 if objects == Objects::This => self.departed_source_counters(kind),
                n => n,
            },
        })
    }

    /// The counters of `kind` the ability's source had as it last existed on the
    /// battlefield, from the last-known row kept as it left (see CR 603.10a), or zero with no
    /// row. A row keeps the +1/+1, -1/-1 and loyalty counters.
    #[cold]
    #[inline(never)]
    fn departed_source_counters(&self, kind: CounterKind) -> i64 {
        self.subject
            .of
            .source
            .and_then(|source| self.s.last_known(source))
            .map_or(0, |row| row.counters.of_field(kind).to_i64())
    }

    /// What `read` says of the object the ability triggered on as it last existed on the
    /// battlefield, from the row kept as it left ([`crate::stack::trigger`]'s look-back), or zero
    /// with no row.
    #[cold]
    #[inline(never)]
    fn departed_triggered_on(
        &self,
        read: impl Fn(&vellum_kernel::state::LastKnown<L>) -> i64,
    ) -> i64 {
        (self.subject.info.object)
            .and_then(|object| self.s.last_known(object))
            .map_or(0, read)
    }

    /// Whether the ability's cost took an object that has since left its zone (see CR 400.7).
    fn paid_gone(&self) -> bool {
        self.paid_object()
            .is_some_and(|paid| !self.s.is_current(paid))
    }

    /// What `read` says of the object the ability's cost took as it last existed, from the row
    /// kept as it left (CR 608.2h), or zero with no row.
    #[cold]
    #[inline(never)]
    fn departed_paid(&self, read: impl Fn(&vellum_kernel::state::LastKnown<L>) -> i64) -> i64 {
        self.paid_object()
            .and_then(|object| self.s.last_known(object))
            .map_or(0, read)
    }

    /// The counters of this kind on the players named by the amount (see CR 122.1).
    #[cold]
    #[inline(never)]
    fn player_counter_total(&self, players: Players, kind: CounterKind) -> i64 {
        self.players(players)
            .in_seat_order()
            .map(|player| self.s.player_counters_of(player, kind).to_i64())
            .sum()
    }

    /// The value of an [`Amount::If`]: its `then` while its condition holds, else its
    /// `otherwise`.
    #[cold]
    #[inline(never)]
    fn value_if(&self, amount: Amount) -> Result<i64, Full> {
        let Amount::If {
            condition,
            then,
            otherwise,
        } = amount
        else {
            return self.value(amount);
        };
        if self.try_holds(condition)? {
            self.value(*then)
        } else {
            self.value(*otherwise)
        }
    }

    /// The devotion of the players `players` names to `colors` ([CR 700.5]): "A player's
    /// devotion to [color 1] and [color 2] is equal to the number of mana symbols among the
    /// mana costs of permanents that player controls that are [color 1], [color 2], or both
    /// colors." Each symbol counts once, a hybrid symbol if either of its colors is one of
    /// `colors`. The costs are the permanents' copiable ones (see CR 700.5a), and a
    /// permanent's controller is the one the layers give it.
    ///
    /// [CR 700.5]: https://yawgatog.com/resources/magic-rules/#R7005
    #[cold]
    #[inline(never)]
    fn devotion(&self, players: Players, colors: Colors) -> i64 {
        let who = self.players(players);
        let mut n: i64 = 0;
        for &slot in self.s.battlefield() {
            if !who.contains(self.s.controller(slot)) {
                continue;
            }
            let mult = i64::try_from(self.s.multiplicity(slot)).unwrap_or(i64::MAX);
            let cost = self.s.copiable(slot).mana_cost(self.t);
            let symbols = i64::from(devotion_symbols(cost, colors));
            n = n.saturating_add(symbols.saturating_mul(mult));
        }
        n
    }

    /// The game-wide total for players named by the effect.
    fn spells_cast_this_game(&self, players: Players) -> i64 {
        self.players(players)
            .in_seat_order()
            .map(|player| self.s.spells_cast_this_game(player).to_i64())
            .fold(0, i64::saturating_add)
    }

    /// The total of `count` this turn over the players `players` names.
    fn counted(&self, players: Players, count: Count) -> i64 {
        let who = self.players(players);
        let each = who.in_seat_order();
        each.map(|player| self.s.counted(count, player).to_i64())
            .sum()
    }

    /// The value of `amount` as its instruction is reached (CR 608.2h), never less than zero
    /// ([CR 107.1b](https://yawgatog.com/resources/magic-rules/#R1071b)): "If a calculation
    /// that would determine the result of an effect yields a negative number, zero is used
    /// instead".
    pub fn amount(&self, amount: Amount) -> Result<L::Count, Full> {
        L::Count::try_from_i64(self.value(amount)?.max(0)).ok_or(Full::here())
    }

    /// The non-negative value of `amount` as a count of cards or choices (CR 608.2h, CR 107.1b),
    /// saturated at `u32::MAX` so a large dynamic value never stalls before comparing with the
    /// eligible zone.
    pub(crate) fn count_amount(&self, amount: Amount) -> Result<u32, Full> {
        Ok(u32::try_from(self.value(amount)?.max(0)).unwrap_or(u32::MAX))
    }

    /// Reads an amount for a caller whose instruction still takes a byte, such as choosing
    /// how many targets to allow.
    pub(crate) fn byte_amount(&self, amount: Amount) -> Result<u8, Full> {
        u8::try_from(self.value(amount)?.max(0)).map_err(|_| Full::here())
    }
}

/// Under [CR 107.1a], "If a spell or ability could generate a fractional number, the spell
/// or ability will tell you whether to round up or down."
///
/// [CR 107.1a]: https://yawgatog.com/resources/magic-rules/#R1071a
fn round_half(value: i64, round_up: bool) -> i64 {
    let half = value.div_euclid(2);
    half + i64::from(round_up && value.rem_euclid(2) != 0)
}

/// The mana value of a permanent as it last existed on the battlefield, from the mana cost of its
/// copiable values' face up (see CR 202.3): a permanent has one face up, so no halves combine.
#[allow(
    clippy::disallowed_methods,
    reason = "a permanent's last known mana value is that of the one face it had up"
)]
fn known_mana_value<L: Layout>(
    t: &crate::table::GameTable,
    row: &vellum_kernel::state::LastKnown<L>,
) -> i64 {
    i64::try_from(row.copiable.face(t).cost.total(0)).unwrap_or(i64::MAX)
}
