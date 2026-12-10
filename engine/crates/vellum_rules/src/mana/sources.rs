//! What can make mana: the sources a player's mana abilities form, in classes of
//! interchangeable permanents.
//!
//! Implements: CR 302.6, CR 702.10c

mod costly;
mod fixed;
mod production;
mod restricted;
mod split;
mod supply;

pub use production::mana_contribution;
pub(super) use production::{
    amount_alternatives, may_have_rich_mana, needs_change_scan, sacrifice_without_tap, source,
    source_unless_changed,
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
use vellum_kernel::stacks::TokenMultiplicity as _;

use super::changes::ChangeScan;
use super::remembered::{self, Paying};
use super::rich::Extra;
use super::solver::PlanRef;
use super::{CLASSES, KINDS, Taps};
use split::{link_twins, push_stack, twin_count};

/// Interchangeable sources: the same mana, and nothing else to do with them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct Class<L: Layout = Small> {
    /// The kinds of mana each makes, a bit per [`ManaColor`].
    pub(super) kinds: u8,
    pub(super) amount: u8,
    /// The flexibility rank (§10): fewer kinds first, then sources with no other ability,
    /// and sources a plan consumes last. Lower ranks are tapped first.
    pub(super) rank: u8,
    /// How many members are in `members`, kept beside it so `count()` is a byte load.
    pub(super) count: u8,
    pub(super) members: Bitboard<L::Slot>,
    /// The least card among the members, which orders classes of one rank.
    pub(super) least: crate::query::DefinitionKey<L::Card>,
    /// Bit flags: [`CLASS_CONSUMED`], [`CLASS_RESTRICTED`], [`CLASS_RIDER`], [`CLASS_COSTLY`],
    /// [`CLASS_HAND`], [`CLASS_SPLIT`], [`CLASS_ALTERNATIVE`].
    pub(super) flags: u8,
    /// Of a restricted class, the class of the same member's unrestricted mana, if it has
    /// one, and of that class, the restricted one: tapping the permanent for one leaves it
    /// tapped for the other. Likewise of a consumed class whose member also taps for mana
    /// without being sacrificed ([`sacrifice_alternative`]), and of that other class. Likewise
    /// of the class of the larger amount of a source whose mana abilities make two amounts
    /// ([`CLASS_ALTERNATIVE`]), and of the class of its smaller amount. [`NO_TWIN`] for none: a byte, so that the class stays 40 bytes, which a plan's search
    /// copies.
    pub(super) twin: u8,
}

// A plan's search copies classes: they stay 40 bytes, and what the rich path needs of a
// source goes in [`Sources::extras`].
const _: () = assert!(size_of::<Class<Small>>() == 40);

pub(super) const CLASS_CONSUMED: u8 = 1;
const CLASS_RESTRICTED: u8 = 2;
const CLASS_RIDER: u8 = 4;
/// Its members' mana ability does more than add mana ([`crate::table::is_costly`]), as "This
/// land deals 2 damage to you." says: a plan taps it only where the other sources cannot pay.
const CLASS_COSTLY: u8 = 8;
/// Cards in the payer's hand whose mana ability exiles them (`mana::hand`): consumed too.
pub(super) const CLASS_HAND: u8 = 16;
/// One of the classes that a single slot's stack of more than 255 tokens is split into
/// ([`push_stack`]). No other source joins such a class: a payment takes a class's taps from
/// its members in card order, counting each member's whole stack, so a second slot beside a
/// part of a stack could be tapped for the part's taps while the stack's other classes tap
/// the same tokens again.
const CLASS_SPLIT: u8 = 32;
/// The class of the larger amount of a source whose mana abilities for {T} alone make two
/// different amounts ([`amount_alternatives`]), as Ancient Tomb under Yavimaya, Cradle of
/// Growth taps for {G} or for {C}{C}. Its twin ([`Class::twin`]) is the class of the smaller
/// amount, and a plan taps the source for one or the other.
const CLASS_ALTERNATIVE: u8 = 64;
/// The flags of a class whose taps count against its twin's ([`Class::is_twin`]).
const TWIN_FLAGS: u8 = CLASS_RESTRICTED | CLASS_CONSUMED | CLASS_ALTERNATIVE;

/// [`Class::twin`] of a class with none.
pub(super) const NO_TWIN: u8 = u8::MAX;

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

    /// Whether `mult` more sources fit: a plan counts a class's taps in a `u8`, so sources past
    /// 255 interchangeable ones, whether from many slots or from one stack of tokens, form
    /// another class. A part of a split stack takes no other source ([`CLASS_SPLIT`]).
    #[inline]
    pub(super) fn has_room(&self, mult: u64) -> bool {
        // Only a layout with stacks splits one, and there a class holds one source at a time.
        (!L::Multiplicity::SUPPORTED || self.flags & CLASS_SPLIT == 0)
            && mult <= u64::from(u8::MAX - self.count)
    }

    /// Whether it is a restricted, consumed or alternative class ([`CLASS_ALTERNATIVE`]) whose
    /// member has another class: its taps are counted with that class's.
    pub(super) fn is_twin(&self) -> bool {
        (self.flags & TWIN_FLAGS != 0) && self.twin != NO_TWIN
    }

    /// Whether it is the class of the larger amount of a source whose mana abilities make two
    /// amounts ([`CLASS_ALTERNATIVE`]).
    #[inline]
    pub(super) fn is_alternative(&self) -> bool {
        self.flags & CLASS_ALTERNATIVE != 0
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
    pub(super) classes: L::Queue<Class<L>, CLASSES>,
    /// Accepted remembered mana, with each entry's place in the pool, its [`ManaColor`]
    /// index and whether its restriction has a rider.
    remembered: L::Queue<(u8, u8, bool), 4>,
    restricted: bool,
    /// Whether any mana activation sacrifices its source.
    pub(super) has_consumed: bool,
    /// Whether any class makes more than one mana per tap.
    pub(super) has_several: bool,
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

pub(super) use super::limits::allowed;

/// Whether a source whose face has the facts `facts`, and which [`source`] found makes one mana
/// at a time and has another ability, may have mana abilities of two amounts
/// ([`amount_alternatives`]), which [`source`] reads as one mana: whether its face has a mana
/// ability that makes several, or the game's cards grant mana abilities. A source that also
/// makes restricted mana stays one class, since a class has one twin.
#[inline]
pub(super) fn may_make_two_amounts(t: &GameTable, facts: crate::table::FaceFacts) -> bool {
    (facts.taps_for_multiple() || t.can(Capability::GrantsMana)) && !facts.has_restricted_mana
}

/// The rank (§10) of a class of sources that make `kinds`, that have another ability if `other`,
/// and whose mana ability does more than add mana if `costly`.
fn source_rank(kinds: u8, other: bool, costly: bool) -> u8 {
    if costly {
        COSTLY_RANK
    } else {
        u8::try_from(kinds.count_ones()).expect("number of bits in a byte") * 2 + u8::from(other)
    }
}

/// Adds the two classes of a source whose mana abilities for {T} alone make two amounts, the
/// permanent in `slot` with `stack` tokens, as [`amount_alternatives`] found them: the class
/// of its smaller amount, and the class of its larger one, its twin ([`CLASS_ALTERNATIVE`]),
/// which counts its taps against the first's. The twin ranks no lower than the first, so that
/// a plan's search counts the first's taps before it, and neither is split.
fn push_amounts<L: Layout>(
    classes: &mut L::Queue<Class<L>, CLASSES>,
    s: &State<L>,
    slot: L::Slot,
    amounts: [(u8, u8, bool); 2],
    stack: u64,
) -> Result<(), Full> {
    let mut rank = 0;
    for (i, (kinds, amount, costly)) in amounts.into_iter().enumerate() {
        rank = rank.max(source_rank(kinds, true, costly));
        let flags =
            if costly { CLASS_COSTLY } else { 0 } | if i == 1 { CLASS_ALTERNATIVE } else { 0 };
        classes.push(Class {
            kinds,
            amount,
            rank,
            count: twin_count(stack),
            members: Bitboard::single(slot),
            least: s.definition(slot).key(),
            flags,
            twin: NO_TWIN,
        })?;
    }
    Ok(())
}

/// The rank of every class whose mana ability does more than add mana, above any other source
/// a plan only taps: kinds count for at most five colors and {C}, two ranks each.
const COSTLY_RANK: u8 = 14;
// Two ranks per kind, followed by the rank reserved for costly sources.
const _: () = assert!(2 * KINDS + 2 == COSTLY_RANK as usize);

/// The rank of every class a plan consumes, above any other source's.
pub(super) const CONSUMED_RANK: u8 = COSTLY_RANK + 1;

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
/// characteristics, which are at their places in the battlefield list. Each search for mana
/// sources leaves out those [`locked`] says.
pub(super) fn controlled<L: Layout>(
    s: &State<L>,
    player: Seat,
) -> impl Iterator<Item = (L::Slot, &Derived<L>)> + '_ {
    s.permanents_with_derived()
        .filter(move |(_, d)| d.controller == player)
}

pub(super) use crate::continuous::rule_change::{Lock, mana_locked as locked};

/// For [`Sources::of`] in a game with a mana ability that works in a hand or a card that stops
/// mana abilities: adds the classes of the cards in `player`'s hand that make mana there to
/// `out`, and combines the mana locks with the existing exclusions.
#[cold]
#[inline(never)]
fn hand_and_locked<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    exclude: Bitboard<L::Slot>,
    out: &mut Sources<L>,
) -> Result<Lock<L>, Full> {
    if t.can(Capability::HandMana) {
        super::hand::classes(s, t, player, exclude, out)?;
    }
    Ok(locked(s, t, player).excluding(exclude))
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
        // The permanents whose mana abilities a rule change stops, once for the search, are
        // excluded with them: tested together, a game with neither card asks one AND.
        let exclude = if t.can_either(Capability::HandMana, Capability::ManaLocks) {
            hand_and_locked(s, t, player, exclude, &mut out)?
        } else {
            Lock::NONE.excluding(exclude)
        };
        let classes = &mut out.classes;
        for (slot, d) in controlled(s, player) {
            if exclude.stops(slot, d) {
                continue;
            }
            if reads_restrictions
                && s.definition(slot).facts(t).has_restricted_mana
                && can_tap(s, player, slot, d)
                && !(rich_mana && super::rich::has_extra_mana(s, t, slot))
            {
                restricted_slots.push(slot)?;
            }
            let plain = source_unless_changed(s, t, player, slot, d, |mana| {
                live_changes
                    && needs_change_scan(s, t, slot, d, mana)
                    && change_scan.matches(s, t, slot)
            });
            let Some((kinds, amount, other, consumed)) = plain else {
                if rich_mana && may_have_rich_mana(s, t, slot) {
                    let changes = live_changes.then(|| change_scan.matching(s, t, slot));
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
            let stack = s.multiplicity(slot);
            if consumed {
                debug_assert!(!other);
                out.has_consumed = true;
                let class = Class::<L> {
                    kinds,
                    amount,
                    rank: CONSUMED_RANK,
                    count: 0,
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
                        && c.has_room(stack)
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
                    c.count += u8::try_from(stack).expect("`has_room` bounds the count");
                } else {
                    push_stack(classes, class, stack, true)?;
                }
                continue;
            }
            // A source that may also sacrifice itself for mana has a consumed class of its
            // own beside its other class, its twin: a plan taps it for one or the other.
            let alternative_mana = sacrifice_alternative(s, t, player, slot, alternatives);
            let alternative = alternative_mana.is_some();
            if let Some((kinds, amount)) = alternative_mana {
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
                    count: twin_count(stack),
                    members: Bitboard::single(slot),
                    least: s.definition(slot).key(),
                    flags: CLASS_CONSUMED,
                    twin: NO_TWIN,
                })?;
                twins = true;
            }
            // Read only of a source with another ability, which a costly one is, and which one
            // whose mana abilities make two amounts is.
            let facts = other.then(|| s.definition(slot).facts(t));
            if !alternative
                && amount == 1
                && facts.is_some_and(|f| may_make_two_amounts(t, f))
                && let Some(amounts) = amount_alternatives(s, t, player, slot)
            {
                push_amounts(classes, s, slot, amounts, stack)?;
                out.has_several = true;
                any_costly |= amounts.iter().any(|&(.., costly)| costly);
                twins = true;
                continue;
            }
            let costly = facts.is_some_and(|f| f.has_costly_mana);
            let rank = source_rank(kinds, other, costly);
            // A source with another ability is a class of its own: tapping it for mana
            // costs that ability, so it is never interchangeable.
            if let Some(i) = classes.iter().position(|c| {
                !other
                    && !c.is_consumed()
                    && c.kinds == kinds
                    && c.amount == amount
                    && c.rank == rank
                    && c.has_room(stack)
            }) {
                let c = &mut classes.as_mut_slice()[i];
                c.members.insert(slot);
                c.count += u8::try_from(stack).expect("`has_room` bounds the count");
                c.least = c.least.min(s.definition(slot).key());
            } else {
                let mut members = Bitboard::EMPTY;
                members.insert(slot);
                let class = Class::<L> {
                    kinds,
                    amount,
                    rank,
                    count: 0,
                    members,
                    least: s.definition(slot).key(),
                    flags: if costly { CLASS_COSTLY } else { 0 },
                    twin: NO_TWIN,
                };
                // A source with a sacrifice alternative is one class beside its twin, which
                // counts its taps against this one's ([`Class::twin`]), so it is never split.
                push_stack(classes, class, stack, !alternative)?;
                any_costly |= costly;
            }
        }
        if reads_restrictions {
            if !restricted_slots.is_empty() {
                out.restricted = restricted::restricted_classes(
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
    /// have no [`sacrifice_alternative`] or [`amount_alternatives`].
    #[inline]
    pub(super) fn has_memory(&self) -> bool {
        self.memory
    }

    /// Whether a source's mana abilities make two amounts ([`CLASS_ALTERNATIVE`]).
    #[inline]
    pub(super) fn has_alternatives(&self) -> bool {
        self.classes().iter().any(Class::is_alternative)
    }

    /// Whether a class is restricted or the pool holds mana that remembers the payment
    /// accepts: [`Sources::has_memory`] less the twins, whose taps a plan's search counts
    /// together but whose mana pays as any other source's does.
    #[inline]
    pub(super) fn remembers(&self) -> bool {
        self.restricted || !self.remembered.is_empty()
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

    /// Whether paying by `plan` only taps permanents and spends mana: no rich sequence, and
    /// no source it sacrifices, exiles from the hand or pays life for ([`Class::is_costly`]).
    pub(crate) fn only_taps(&self, plan: PlanRef<'_, L>) -> bool {
        const CHANGES: u8 = CLASS_CONSUMED | CLASS_COSTLY | CLASS_HAND;
        plan.sequence.is_none()
            && (self.classes().iter().zip(plan.taps.iter()))
                .all(|(c, &n)| n == 0 || c.flags & CHANGES == 0)
    }

    /// Adds to `tapped` one tap of the source in `slot`, in the class that counts its taps: the
    /// one class that holds it and is no twin ([`Class::is_twin`]), or of a stack split into
    /// several classes ([`CLASS_SPLIT`]), the first with a source left.
    pub(super) fn tap_one(&self, tapped: &mut Taps<L>, slot: L::Slot) {
        for (i, c) in self.classes().iter().enumerate() {
            if c.members.contains(slot)
                && !c.is_twin()
                && (!L::Multiplicity::SUPPORTED
                    || c.flags & CLASS_SPLIT == 0
                    || tapped[i] < c.count)
            {
                tapped[i] += 1;
                return;
            }
        }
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
