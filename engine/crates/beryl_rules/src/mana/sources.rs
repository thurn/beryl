//! What can make mana: the sources a player's mana abilities form, in classes of
//! interchangeable permanents.
//!
//! Implements: CR 302.6, CR 702.10c

mod costly;
mod fixed;
mod production;

pub use production::mana_contribution;
pub(super) use production::{
    may_have_rich_mana, sacrifice_without_tap, source, source_unless_changed,
};

use crate::bitboard::Bitboard;
use crate::card::AbilityKind;
#[cfg(doc)]
use crate::card::ManaColor;
use crate::card::{CostAction, Keywords, ObjectAbility, Types};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue, Small, Table};
use crate::state::{Derived, State};
use crate::table::{Capability, GameTable, is_sacrificed};

use super::changes::{ChangeScan, MatchingChanges};
use super::remembered::{self, Paying};
use super::rich::Extra;
use super::solver::PlanRef;
use super::{CLASSES, KINDS, Taps, units::Supply};

/// Interchangeable sources: the same mana, and nothing else to do with them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct Class<L: Layout = Small> {
    /// The kinds of mana each makes, a bit per [`ManaColor`].
    pub(super) kinds: u8,
    pub(super) amount: u8,
    /// The flexibility rank (§10): fewer kinds first, then sources with no other ability,
    /// and sources a plan consumes last. Lower ranks are tapped first.
    rank: u8,
    /// How many members are in `members`, kept beside it so `count()` is a byte load.
    count: u8,
    pub(super) members: Bitboard<L::Slot>,
    /// The least card among the members, which orders classes of one rank.
    least: crate::query::DefinitionKey<L::Card>,
    /// Bit flags: [`CLASS_CONSUMED`], [`CLASS_RESTRICTED`], [`CLASS_RIDER`], [`CLASS_COSTLY`],
    /// [`CLASS_HAND`].
    flags: u8,
    /// Of a restricted class, the class of the same member's unrestricted mana, if it has
    /// one, and of that class, the restricted one: tapping the permanent for one leaves it
    /// tapped for the other. Likewise of a consumed class whose member also taps for mana
    /// without being sacrificed ([`sacrifice_alternative`]), and of that other class.
    /// [`NO_TWIN`] for none: a byte, so that the class stays 40 bytes, which a plan's search
    /// copies.
    twin: u8,
}

// A plan's search copies classes: they stay 40 bytes, and what the rich path needs of a
// source goes in [`Sources::extras`].
const _: () = assert!(size_of::<Class<Small>>() == 40);

const CLASS_CONSUMED: u8 = 1;
const CLASS_RESTRICTED: u8 = 2;
const CLASS_RIDER: u8 = 4;
/// Its members' mana ability does more than add mana ([`crate::table::is_costly`]), as "This
/// land deals 2 damage to you." says: a plan taps it only where the other sources cannot pay.
const CLASS_COSTLY: u8 = 8;
/// Cards in the payer's hand whose mana ability exiles them (`mana::hand`): consumed too.
const CLASS_HAND: u8 = 16;

/// [`Class::twin`] of a class with none.
const NO_TWIN: u8 = u8::MAX;

impl<L: Layout> Class<L> {
    #[inline]
    pub(super) fn count(&self) -> u8 {
        self.count
    }

    #[inline]
    pub(super) fn is_consumed(&self) -> bool {
        self.flags & CLASS_CONSUMED != 0
    }

    #[inline]
    pub(super) fn is_restricted(&self) -> bool {
        self.flags & CLASS_RESTRICTED != 0
    }

    #[inline]
    pub(super) fn has_rider(&self) -> bool {
        self.flags & CLASS_RIDER != 0
    }

    #[inline]
    pub(super) fn is_costly(&self) -> bool {
        self.flags & CLASS_COSTLY != 0
    }

    /// Whether its members are cards in the payer's hand, not permanents (`mana::hand`).
    #[inline]
    pub(super) fn is_hand(&self) -> bool {
        self.flags & CLASS_HAND != 0
    }

    /// Whether another source fits: a plan counts a class's taps in a `u8`, so in a layout of
    /// more slots than that, sources past 255 interchangeable ones form another class.
    fn has_room(&self) -> bool {
        self.count < u8::MAX
    }

    /// Whether it is a restricted or consumed class whose member has another class: its taps
    /// are counted with that class's.
    pub(super) fn is_twin(&self) -> bool {
        (self.flags & (CLASS_RESTRICTED | CLASS_CONSUMED) != 0) && self.twin != NO_TWIN
    }

    /// The class of the same member's other mana, if it has one ([`Class::twin`]).
    pub(super) fn twin(&self) -> Option<u8> {
        (self.twin != NO_TWIN).then_some(self.twin)
    }
}

/// A player's untapped sources, by class in rank order.
#[derive(Clone, Debug, Default)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct Sources<L: Layout = Small> {
    classes: L::Queue<Class<L>, CLASSES>,
    /// Accepted remembered mana, with each entry's place in the pool, its [`ManaColor`]
    /// index and whether its restriction has a rider.
    remembered: L::Queue<(u8, u8, bool), 4>,
    restricted: bool,
    /// Whether any mana activation sacrifices its source.
    pub(super) has_consumed: bool,
    /// Whether any class makes more than one mana per tap.
    has_several: bool,
    /// Whether any class is costly ([`Class::is_costly`]), and then what tapping each costly
    /// class's source costs its controller in life and the life they have
    /// ([`costly::LifePrices`]).
    pub(super) costly: Option<Box<costly::LifePrices>>,
    /// Whether a class is restricted, a source has twin classes ([`Class::twin`]) or the pool
    /// holds mana that remembers the payment accepts ([`Sources::has_memory`]), found once as
    /// the sources are.
    memory: bool,
    /// Bit `i` is set if `remembered[i]` has a rider.
    rider_remembered: u8,
    /// Bit `i` is set if `classes[i]` has a rider (for `i < 32`).
    rider_classes: u32,
    /// What the rich path plans with beside the classes (`mana::rich`): empty otherwise.
    pub(super) extras: Vec<Extra<L>>,
}

pub(super) use super::changes::allowed;

/// The rank of every class whose mana ability does more than add mana, above any other source
/// a plan only taps: kinds count for at most five colors and {C}, two ranks each.
const COSTLY_RANK: u8 = 14;
// Two ranks per kind, followed by the rank reserved for costly sources.
const _: () = assert!(2 * KINDS + 2 == COSTLY_RANK as usize);

/// The rank of every class a plan consumes, above any other source's.
const CONSUMED_RANK: u8 = COSTLY_RANK + 1;

/// The rank of every restricted class, the last: after the class of the same permanent's
/// unrestricted mana, which a plan's search counts first.
const RESTRICTED_RANK: u8 = CONSUMED_RANK + 1;

/// Whether `player` may tap the permanent in `slot`, whose derived characteristics are `d`,
/// for an ability's {T} cost now: they control it, it is untapped, and a creature has been
/// theirs since their most recent turn began ([CR 302.6]): "A creature's activated ability
/// with the tap symbol ... in its activation cost can't be activated unless the creature has
/// been under its controller's control continuously since their most recent turn began."
/// Haste lifts that ([CR 702.10c]): "If a creature has haste, its controller can activate its
/// activated abilities whose cost includes the tap symbol or the untap symbol even if that
/// creature hasn't been controlled by that player continuously since their most recent turn
/// began."
///
/// [CR 302.6]: https://yawgatog.com/resources/magic-rules/#R3026
/// [CR 702.10c]: https://yawgatog.com/resources/magic-rules/#R70210c
// Inline everywhere: every payability check asks it of each permanent its player controls.
#[allow(clippy::inline_always)]
#[inline(always)]
pub(super) fn can_tap<L: Layout>(
    s: &State<L>,
    player: Seat,
    slot: L::Slot,
    d: &Derived<L>,
) -> bool {
    let o = s.object(slot);
    d.controller == player
        && !o.is_tapped()
        && !(d.types.intersects(Types::CREATURE)
            && o.is_summoning_sick()
            && !d.keywords.contains(Keywords::HASTE))
}

/// The permanents `player` controls, in battlefield order: read from their derived
/// characteristics, which are at their places in the battlefield list.
pub(super) fn controlled<L: Layout>(
    s: &State<L>,
    player: Seat,
) -> impl Iterator<Item = (L::Slot, &Derived<L>)> + '_ {
    s.permanents_with_derived()
        .filter(move |(_, d)| d.controller == player)
}

/// The second way a source `player` controls makes mana, the permanent in `slot`,
/// which [`source`] found makes mana for {T} alone: its mana ability that sacrifices it
/// ([`is_sacrificed`]), as "{T}, Sacrifice this land: Add {U}{U}." beside
/// "{T}: Add {U}.". The kinds of mana it makes and how much. Each is a mana ability of its own,
/// and its controller chooses which to activate (see
/// [CR 605.3a](https://yawgatog.com/resources/magic-rules/#R6053a)): "A player may activate an
/// activated mana ability whenever they have priority". `alternatives` is whether the game's cards have such a face
/// ([`Capability::SacrificeAlternative`]): in a game with none, nothing more is read.
#[inline]
pub(super) fn sacrifice_alternative<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    alternatives: bool,
) -> Option<(u8, u8)> {
    if !alternatives {
        return None;
    }
    read_alternative(s, t, player, slot)
}

/// [`sacrifice_alternative`] in a game whose cards have such a face. Out of line.
#[cold]
#[inline(never)]
fn read_alternative<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
) -> Option<(u8, u8)> {
    find_alternative(s, t, player, slot).map(|(_, made)| (made.colors, made.amount))
}

/// The ability of the permanent in `slot` that [`sacrifice_alternative`] activates.
pub(super) fn alternative_ability<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
) -> Option<ObjectAbility> {
    find_alternative(s, t, s.controller(slot), slot).map(|(ability, _)| ability)
}

/// The first mana ability that sacrifices the permanent in `slot` and that `player` may
/// activate now, and the mana it makes.
fn find_alternative<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
) -> Option<(ObjectAbility, crate::card::ManaSet)> {
    s.abilities(t, slot)
        .find(|&(ability, a)| {
            is_sacrificed(a)
                && (!a.cost().does(CostAction::Tap) || can_tap(s, player, slot, s.derived(slot)))
                && allowed(s, t, slot, a, player, || s.ability_words(slot, ability))
        })
        .map(|(ability, a)| (ability, a.produces()))
}

/// Whether `ability` of the permanent in `slot` is the mana ability [`sacrifice_alternative`]
/// finds: one that sacrifices its source, which also makes mana for {T}
/// alone, which priority offers as an option of its own.
pub(crate) fn is_alternative<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    ability: ObjectAbility,
) -> bool {
    t.can(Capability::SacrificeAlternative)
        && s.abilities(t, slot).any(|(a, printed)| {
            a == ability && printed.kind() == AbilityKind::Mana && is_sacrificed(printed)
        })
        && source(s, t, s.controller(slot), slot, s.derived(slot))
            .is_some_and(|(.., consumed)| !consumed)
}

/// The most a source makes that can tap for `kinds` and `amount` or, as its twin, for
/// `twin`'s kinds and amount, as one count of units of some kinds: the larger amount of one
/// kind where both make the same kinds, and one amount of either's kinds where they differ.
/// Where the two differ in both kinds and amount, this is the smaller amount, which never
/// says that a source pays what it cannot.
pub(super) fn capacity(kinds: u8, amount: u8, twin: Option<(u8, u8)>) -> (u8, u8) {
    match twin {
        None => (kinds, amount),
        Some((k, n)) if k == kinds => (kinds, amount.max(n)),
        Some((k, n)) => (kinds | k, amount.min(n)),
    }
}

impl<L: Layout> Sources<L> {
    /// The usable sources `player` controls, but those in `exclude`, for a payment of what
    /// `paying` is for, and in a game whose cards have a mana ability that works in a hand, the
    /// cards in their hand that make mana there.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn of(
        s: &State<L>,
        t: &GameTable,
        player: Seat,
        exclude: Bitboard<L::Slot>,
        paying: Paying<L>,
    ) -> Result<Self, Full> {
        // Built in place: a copy of its classes costs every payment.
        let mut out = Sources::<L>::default();
        let alternatives = t.can(Capability::SacrificeAlternative);
        let rich_mana = t.can_either(Capability::PricedMana, Capability::ManaChanges);
        let live_changes = rich_mana && s.has_mana_changes();
        let change_scan = ChangeScan::new();
        let reads_restrictions = paying.reads_restrictions(t);
        let mut restricted_slots: L::Queue<L::Slot, 16> = Default::default();
        let mut twins = false;
        let mut any_costly = false;
        let mut rich_activations = Vec::new();
        // Before the permanents, while `exclude` is read anyway: kept past their loop, it cost
        // the rollout benchmark 0.1% in a game with no such card. The sort below puts these
        // classes after every source that costs nothing to use.
        if t.can(Capability::HandMana) {
            hand_classes(s, t, player, exclude, &mut out)?;
        }
        let classes = &mut out.classes;
        for (slot, d) in controlled(s, player) {
            if exclude.contains(slot) {
                continue;
            }
            if reads_restrictions
                && s.definition(slot).facts(t).has_restricted_mana
                && can_tap(s, player, slot, d)
                && !(rich_mana && super::rich::has_extra_mana(s, t, slot))
            {
                restricted_slots.push(slot)?;
            }
            let mut changes = None;
            let plain = source_unless_changed(s, t, player, slot, d, || {
                if !live_changes {
                    return false;
                }
                let found = change_scan.matching(s, t, slot);
                changes = Some(found);
                found != Ok(MatchingChanges::default())
            });
            let Some((kinds, amount, other, consumed)) = plain else {
                if rich_mana && may_have_rich_mana(s, t, slot) {
                    out.memory |= super::rich::collect_extra(
                        s,
                        t,
                        player,
                        slot,
                        d,
                        paying,
                        changes,
                        &mut out.extras,
                        &mut rich_activations,
                    )?;
                }
                continue;
            };
            if amount > 1 {
                out.has_several = true;
            }
            if consumed {
                debug_assert!(!other);
                out.has_consumed = true;
                let class = Class {
                    kinds,
                    amount,
                    rank: CONSUMED_RANK,
                    count: 1,
                    members: Bitboard::single(slot),
                    least: s.definition(slot).key(),
                    flags: CLASS_CONSUMED,
                    twin: NO_TWIN,
                };
                // Only permanents of one card are interchangeable when spending one: the
                // payment sacrifices whichever comes first.
                let same = |c: &Class<L>| {
                    c.is_consumed()
                        && !c.is_hand()
                        && c.has_room()
                        && c.least == s.definition(slot).key()
                        && {
                            // A twin's class has its one member.
                            let member = c.members.min(|m| m).expect("a class has a member");
                            sacrifice_alternative(s, t, player, member, alternatives).is_none()
                        }
                };
                if let Some(i) = classes.iter().position(same) {
                    let c = &mut classes.as_mut_slice()[i];
                    c.members.insert(slot);
                    c.count += 1;
                } else {
                    classes.push(class)?;
                }
                continue;
            }
            // A source that may also sacrifice itself for mana has a consumed class of its
            // own beside its other class, its twin: a plan taps it for one or the other.
            if let Some((kinds, amount)) = sacrifice_alternative(s, t, player, slot, alternatives) {
                debug_assert!(
                    other,
                    "a source with a second mana ability is a class of its own"
                );
                out.has_consumed = true;
                if amount > 1 {
                    out.has_several = true;
                }
                classes.push(Class {
                    kinds,
                    amount,
                    rank: CONSUMED_RANK,
                    count: 1,
                    members: Bitboard::single(slot),
                    least: s.definition(slot).key(),
                    flags: CLASS_CONSUMED,
                    twin: NO_TWIN,
                })?;
                twins = true;
            }
            // Read only of a source with another ability, which a costly one is.
            let costly = other && s.definition(slot).facts(t).has_costly_mana;
            let rank = if costly {
                COSTLY_RANK
            } else {
                u8::try_from(kinds.count_ones()).expect("number of bits in a byte") * 2
                    + u8::from(other)
            };
            // A source with another ability is a class of its own: tapping it for mana
            // costs that ability, so it is never interchangeable.
            if let Some(i) = classes.iter().position(|c| {
                !other
                    && !c.is_consumed()
                    && c.kinds == kinds
                    && c.amount == amount
                    && c.rank == rank
                    && c.has_room()
            }) {
                let c = &mut classes.as_mut_slice()[i];
                c.members.insert(slot);
                c.count += 1;
                c.least = c.least.min(s.definition(slot).key());
            } else {
                let mut members = Bitboard::EMPTY;
                members.insert(slot);
                classes.push(Class {
                    kinds,
                    amount,
                    rank,
                    count: 1,
                    members,
                    least: s.definition(slot).key(),
                    flags: if costly { CLASS_COSTLY } else { 0 },
                    twin: NO_TWIN,
                })?;
                any_costly |= costly;
            }
        }
        if reads_restrictions {
            if !restricted_slots.is_empty() {
                out.restricted = restricted_classes(
                    s,
                    t,
                    player,
                    restricted_slots.as_slice(),
                    paying,
                    &mut out.classes,
                )?;
                // "{T}: Add {C}{C}." with a restriction is a source of several mana too.
                out.has_several |= (out.classes.iter()).any(|c| c.is_restricted() && c.amount > 1);
            }
            if !s.player(player).remembered_mana().is_empty() {
                out.remembered = remembered::accepted_entries(s, t, player, paying);
            }
            out.memory |= out.restricted || !out.remembered.is_empty();
        }
        out.memory |= twins;
        // Classes of one rank by card, never by slot, which the game's randomness chose as it
        // dealt the cards to their slots: by the least card of each, as a class may hold
        // several, such as Islands and a modal double-faced card's land face.
        out.classes
            .as_mut_slice()
            .sort_by_key(|c| (c.rank, c.least));
        if out.restricted || twins {
            link_twins(out.classes.as_mut_slice());
        }
        if any_costly {
            out.costly = Some(Box::new(costly::LifePrices::of(
                s,
                t,
                player,
                out.classes.as_slice(),
            )));
        }
        if out.restricted {
            for (i, c) in out.classes.iter().enumerate() {
                if c.has_rider() && i < 32 {
                    out.rider_classes |= 1 << i;
                }
            }
        }
        for (i, &(_, _, rider)) in out.remembered.iter().enumerate() {
            if rider {
                out.rider_remembered |= 1 << i;
            }
        }
        if rich_mana {
            out.has_consumed |= out
                .extras
                .iter()
                .any(|e| e.activations.iter().any(|a| a.consumed));
        }
        Ok(out)
    }

    /// Whether a class is restricted, a source has twin classes or the pool holds mana that
    /// remembers the payment accepts: never in a game whose cards make no restricted mana and
    /// have no [`sacrifice_alternative`].
    #[inline]
    pub(super) fn has_memory(&self) -> bool {
        self.memory
    }

    #[inline]
    pub(super) fn has_several(&self) -> bool {
        self.has_several
    }

    #[inline]
    pub(super) fn has_rider(&self) -> bool {
        self.rider_remembered != 0
            || self.rider_classes != 0
            || self.classes().len() > 32
            || super::rich::has_rider(&self.extras)
    }

    /// The mana that remembers in the pool that the payment accepts
    /// ([`Sources::remembered`]).
    pub(super) fn remembered(&self) -> &[(u8, u8, bool)] {
        self.remembered.as_slice()
    }

    /// Whether a plan spends restricted mana whose restriction has a rider: a plan that does
    /// has a different outcome from one that doesn't (see CR 106.6).
    #[inline]
    pub(super) fn rides(&self, plan: PlanRef<'_, L>) -> bool {
        if !self.memory {
            return false;
        }
        if self.rider_remembered & plan.remembered != 0 {
            return true;
        }
        let mut bits = self.rider_classes;
        while bits != 0 {
            let i = bits.trailing_zeros() as usize;
            if plan.taps[i] > 0 {
                return true;
            }
            bits &= bits - 1;
        }
        if self.classes().len() > 32
            && self.classes()[32..]
                .iter()
                .zip(&plan.taps.as_slice()[32..])
                .any(|(c, &n)| c.has_rider() && n > 0)
        {
            return true;
        }
        super::rich::rides(&self.extras, plan.sequence)
    }

    /// The floating remainder, sources sacrificed, remembered mana spent, whether the spell
    /// gets a rider, for a spell that reads them, the colors spent, and what costly sources
    /// cost ([`Sources::price`]). Plans of one outcome are one choice (§10).
    #[inline]
    #[allow(clippy::type_complexity)]
    pub(super) fn outcome(
        &self,
        p: PlanRef<'_, L>,
    ) -> ([L::Mana; KINDS], u16, u8, bool, u8, (bool, u16)) {
        (
            p.left,
            self.sacrificed(p),
            p.remembered,
            self.rides(p),
            p.colors,
            self.price(p),
        )
    }

    pub(super) fn classes(&self) -> &[Class<L>] {
        self.classes.as_slice()
    }

    /// The units from the pool, untapped sources, and eligible mana that remembers.
    #[inline]
    pub(super) fn units(&self, pool: [L::Mana; KINDS], tapped: &Taps<L>) -> Supply<L> {
        if self.has_memory() {
            return self.units_left(pool, tapped, 0);
        }
        let mut u = Supply::<L>::NONE;
        for (k, &n) in pool.iter().enumerate() {
            u.add(1 << k, n.into());
        }
        for (c, &taps) in self.classes().iter().zip(tapped.iter()) {
            let amount = u16::from(c.amount) * u16::from(c.count() - taps);
            u.add(c.kinds, amount.into());
        }
        u
    }

    /// [`Sources::units`], excluding the remembered mana marked in `spent`. Untapped sources
    /// with twin classes use [`capacity`].
    #[inline]
    pub(super) fn units_left(
        &self,
        pool: [L::Mana; KINDS],
        tapped: &Taps<L>,
        spent: u8,
    ) -> Supply<L> {
        let mut u = Supply::<L>::NONE;
        for (k, &n) in pool.iter().enumerate() {
            u.add(1 << k, n.into());
        }
        self.restricted_units(&mut u, tapped, spent);
        u
    }

    /// [`Sources::units_left`] where a class is restricted or the pool holds mana that remembers.
    #[cold]
    #[inline(never)]
    fn restricted_units(&self, u: &mut Supply<L>, tapped: &Taps<L>, spent: u8) {
        if !self.remembered.is_empty() {
            for (i, &(_, kind, _)) in self.remembered().iter().enumerate() {
                if spent & (1 << i) == 0 {
                    u.add(1 << kind, 1_u8.into());
                }
            }
        }
        let classes = self.classes();
        for (c, &taps) in classes.iter().zip(tapped.iter()) {
            if c.is_twin() {
                continue;
            }
            let (kinds, amount, left) = if let Some(twin) = c.twin() {
                let other = &classes[usize::from(twin)];
                // Remaining untapped sources in this class; saturating at 0 means none left.
                let left = c
                    .count()
                    .saturating_sub(taps)
                    .saturating_sub(tapped[usize::from(twin)]);
                let (kinds, amount) =
                    capacity(c.kinds, c.amount, Some((other.kinds, other.amount)));
                (kinds, amount, left)
            } else {
                (c.kinds, c.amount, c.count() - taps)
            };
            if left > 0 {
                u.add(kinds, (u16::from(amount) * u16::from(left)).into());
            }
        }
    }

    /// How many sources a plan sacrifices, including in a rich sequence.
    #[inline]
    pub(super) fn sacrificed(&self, plan: PlanRef<'_, L>) -> u16 {
        if !self.has_consumed {
            return 0;
        }
        let class_total: u16 = self
            .classes()
            .iter()
            .zip(plan.taps.iter())
            .filter_map(|(c, &n)| c.is_consumed().then_some(u16::from(n)))
            .sum();
        class_total + plan.sequence.map_or(0, |seq| seq.sacrificed(&self.extras))
    }

    /// Whether the source in `slot` is tapped by a plan.
    pub(super) fn taps_slot(&self, tapped: &Taps<L>, slot: L::Slot) -> bool {
        self.classes()
            .iter()
            .zip(tapped.iter())
            .any(|(c, &taps)| c.members.contains(slot) && taps > 0)
    }
}

/// The colors of mana `player` could add now from their pool and untapped sources, a bit per
/// color: what converge could count of a spell they are about to pay for.
pub(crate) fn colors_available<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
) -> Result<u8, Full> {
    let sources = Sources::of(s, t, player, Bitboard::EMPTY, Paying::NOTHING)?;
    let pool = s.player(player).mana().amounts();
    let floating = (0..KINDS).filter(|&k| pool[k] != L::Mana::default());
    let kinds = floating.fold(0, |kinds, k| kinds | 1 << k);
    let kinds = sources
        .classes()
        .iter()
        .fold(kinds, |kinds, c| kinds | c.kinds);
    Ok(kinds & super::colors::COLORS)
}

/// Everything `player` could pay mana with now for what `paying` is for: their pool and
/// untapped sources, but those in `exclude`.
pub(crate) fn available<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    exclude: Bitboard<L::Slot>,
    paying: Paying<L>,
) -> Result<Supply<L>, Full> {
    let sources = Sources::of(s, t, player, exclude, paying)?;
    Ok(sources.units(s.player(player).mana().amounts(), &Table::filled(0)))
}

/// Adds to `out` a consumed class for each card in `player`'s hand, but those in `exclude`,
/// whose mana ability exiles it from the hand (`mana::hand`): one class for the copies of one
/// card, which are interchangeable. Its rank is that of every consumed class, after every source
/// that costs nothing to use, so a plan that keeps the card is found and offered first.
#[cold]
#[inline(never)]
fn hand_classes<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    exclude: Bitboard<L::Slot>,
    out: &mut Sources<L>,
) -> Result<(), Full> {
    super::hand::each_source(s, t, player, exclude, |slot, made| {
        out.has_consumed = true;
        out.has_several |= made.amount > 1;
        let card = s.definition(slot).key();
        let same = |c: &Class<L>| c.is_hand() && c.least == card && c.has_room();
        if let Some(i) = out.classes.iter().position(same) {
            let c = &mut out.classes.as_mut_slice()[i];
            c.members.insert(slot);
            c.count += 1;
            return Ok(());
        }
        out.classes.push(Class {
            kinds: made.colors,
            amount: made.amount,
            rank: CONSUMED_RANK,
            count: 1,
            members: Bitboard::single(slot),
            least: card,
            flags: CLASS_CONSUMED | CLASS_HAND,
            twin: NO_TWIN,
        })
    })
}

/// Adds to `classes` a class of its own for each source `player` controls, but those in
/// `exclude`, whose restricted mana `paying` accepts ([`super::remembered`]), and says
/// whether it added one.
#[cold]
#[inline(never)]
fn restricted_classes<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    restricted_slots: &[L::Slot],
    paying: Paying<L>,
    classes: &mut L::Queue<Class<L>, CLASSES>,
) -> Result<bool, Full> {
    let mut added = false;
    // A [`Small`] payment holds this many restricted sources, and one more is [`Full`]: the
    // game goes on in a larger layout, whose queue grows.
    let mut found: L::Queue<L::Slot, { remembered::RESTRICTED }> = Default::default();
    for &slot in restricted_slots {
        let Some(r) = remembered::restricted_of_slot(s, t, player, slot, s.derived(slot)) else {
            continue;
        };
        found.push(slot)?;
        if !paying.accepts(t, r.restriction, r.chosen_type) {
            continue;
        }
        let rider = u8::from(t.restriction(r.restriction).rider.is_some()) * CLASS_RIDER;
        classes.push(Class {
            kinds: r.kinds,
            amount: r.amount,
            rank: RESTRICTED_RANK,
            count: 1,
            members: Bitboard::single(r.slot),
            least: s.definition(r.slot).key(),
            flags: CLASS_RESTRICTED | rider,
            twin: NO_TWIN,
        })?;
        added = true;
    }
    Ok(added)
}

/// Links each restricted class with the class of its member's unrestricted mana, if it has one,
/// and each consumed class with the class of its member's mana for {T} alone
/// ([`Class::twin`]), once the classes are in their order.
fn link_twins<L: Layout>(classes: &mut [Class<L>]) {
    for i in 0..classes.len() {
        if !classes[i].is_restricted() && !classes[i].is_consumed() {
            continue;
        }
        let member = classes[i].members;
        if let Some(j) = (0..classes.len()).find(|&j| j != i && classes[j].members == member) {
            classes[i].twin = u8::try_from(j).expect("a class index");
            classes[j].twin = u8::try_from(i).expect("a class index");
        }
    }
}
