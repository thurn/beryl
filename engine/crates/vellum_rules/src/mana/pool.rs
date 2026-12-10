//! What a pool and its sources can pay: the funds a cost is checked against.
//!
//! Implements: none. Checks whether the pool and available sources can cover a cost.

use std::cell::OnceCell;
use vellum_card::mana::{HybridCounts as _, SymbolCount};

use vellum_kernel::{Number, UnsignedNumber};

use crate::bitboard::Bitboard;
use crate::card::{ManaCost, Types};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue, Small, Table};
use crate::state::{Derived, State};
use crate::table::{Capability, GameTable};

mod shares;

use self::shares::Shares;
use super::changes::ChangeScan;
use super::remembered::{self, Paying};
use super::sources::{
    Sources, can_tap, capacity, controlled, may_have_rich_mana, needs_change_scan,
    sacrifice_alternative, source, source_unless_changed,
};
use super::{
    CLASSES,
    units::{Either, Groups, Supply},
};

/// A class of sources as `Funds::of` counts them: the kinds of mana, how much, whether the
/// source has another ability, and the card of a source a plan consumes.
type FundsClass<L> = (
    u8,
    u8,
    bool,
    Option<crate::query::DefinitionKey<<L as Layout>::Card>>,
);

/// Adds to the funds `Funds::of` finds the cards in `player`'s hand whose mana ability exiles
/// them (`mana::hand`): their slots, their mana, and a class for each card, as
/// [`Sources::of`] forms them, so that more than it holds is `Full` here too.
#[cold]
#[inline(never)]
fn hand_funds<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    units: &mut Supply<L>,
    slots: &mut Bitboard<L::Slot>,
    classes: &mut L::Queue<FundsClass<L>, CLASSES>,
) -> Result<(), Full> {
    super::hand::each_source(s, t, player, Bitboard::EMPTY, |slot, made| {
        slots.insert(slot);
        units.add(made.colors, made.amount.into());
        // A bit no kind of mana has keeps a card's class in a hand apart from a permanent's
        // of the same card, as `Sources::of` keeps them.
        let class = (
            made.colors | 0x80,
            made.amount,
            false,
            Some(s.definition(slot).key()),
        );
        if !classes.iter().any(|&c| c == class) {
            classes.push(class)?;
        }
        Ok(())
    })
}

/// Source classes shared by the casting checks of one priority decision. Allocated only
/// when a spell needs the rich payability check and the payment cannot use restricted mana.
pub(crate) type CastingSources<L> = OnceCell<Option<Box<Sources<L>>>>;

/// Everything a player could pay mana with now, found once for the many payability checks of
/// one decision: their pool and untapped sources, as units. What a source makes doesn't
/// depend on which others a check excludes, so [`Funds::pays`] answers as [`payable`] does,
/// taking an excluded source's units back out of the whole.
#[derive(Clone, Copy, Debug)]
pub struct Funds<L: Layout = Small> {
    player: Seat,
    /// A source outside the plain scan may contribute, or an outlet may be payable.
    may_have_rich: bool,
    /// The sources' slots.
    slots: Bitboard<L::Slot>,
    /// What the pool and all the sources make.
    pub(super) units: Supply<L>,
    /// The same, grouped, for the checks that exclude none.
    all: Groups<L::ManaSupply>,
    /// What each permanent source added to `units`, for the checks that exclude one.
    shares: Shares<L>,
}

/// A player's mana and the units their creatures or artifacts can pay in its place, when
/// no object can do both. One supply answers every choice of which of those objects to tap.
pub(crate) struct FreeSubstitutes<L: Layout>(Supply<L>);

impl<L: Layout> FreeSubstitutes<L> {
    /// A supply made only of creatures or artifacts, for a spell that forbids spending
    /// mana. Their colors can cover colored or hybrid symbols, and each can cover generic
    /// mana. No permanent contributes colorless mana.
    pub(crate) fn objects_only(
        s: &State<L>,
        objects: Bitboard<L::Slot>,
        kinds: impl Fn(L::Slot) -> u8,
    ) -> Self {
        Self(objects.fold(Supply::<L>::NONE, |mut units, slot| {
            let count = L::Mana::try_from_u64(s.multiplicity(slot)).unwrap_or(L::Mana::MAX);
            units.add(kinds(slot), L::mana_supply(count));
            units
        }))
    }

    pub(crate) fn pays(&self, cost: ManaCost<L::Mana, impl SymbolCount>) -> bool {
        self.0.pays(cost)
    }

    pub(crate) fn pays_after_tapping(
        &self,
        cost: ManaCost<L::Mana, impl SymbolCount>,
        kinds: u8,
    ) -> bool {
        let mut units = self.0;
        units.take(kinds, 1_u8.into());
        units.pays(cost)
    }
}

impl<L: Layout> Funds<L> {
    pub fn of(s: &State<L>, t: &GameTable, player: Seat) -> Result<Funds<L>, Full> {
        if t.can(Capability::ManaLocks) {
            return Self::of_locked(s, t, player);
        }
        Self::gather(s, t, player, |_, _| false)
    }

    /// [`Funds::of`] in a game whose cards stop some mana abilities: the permanents whose mana
    /// abilities `player` can't activate make none of their funds. Out of line.
    #[cold]
    #[inline(never)]
    fn of_locked(s: &State<L>, t: &GameTable, player: Seat) -> Result<Funds<L>, Full> {
        let locked = super::sources::locked(s, t, player);
        match locked.only_types() {
            Some(Types::NONE) => Self::gather(s, t, player, |_, _| false),
            Some(types) => Self::gather(s, t, player, |_, d| d.types.intersects(types)),
            None => Self::gather_filtered(s, t, player, locked),
        }
    }

    /// The fallback for a lock that matched permanents individually.
    #[cold]
    #[inline(never)]
    fn gather_filtered(
        s: &State<L>,
        t: &GameTable,
        player: Seat,
        locked: super::sources::Lock<L>,
    ) -> Result<Funds<L>, Full> {
        Self::gather(s, t, player, |slot, d| locked.stops(slot, d))
    }

    /// [`Funds::of`], leaving out the permanents whose mana abilities are locked.
    #[allow(
        clippy::inline_always,
        reason = "specializes the scan for no lock, locked types, and individual exclusions"
    )]
    #[inline(always)]
    fn gather(
        s: &State<L>,
        t: &GameTable,
        player: Seat,
        locked: impl Fn(L::Slot, &Derived<L>) -> bool,
    ) -> Result<Funds<L>, Full> {
        let mut units = Supply::<L>::from_pool::<L>(&s.player(player).mana().amounts());
        let mut slots = Bitboard::EMPTY;
        let mut shares = Shares::default();
        // The classes [`Sources::of`] would form, so that more than it holds is `Full` here
        // too.
        let mut classes: L::Queue<_, CLASSES> = Default::default();
        let alternatives = t.can(Capability::SacrificeAlternative);
        let mana_changes = t.can(Capability::ManaChanges);
        let mut may_have_rich = t.can(Capability::PricedMana);
        let live_changes = mana_changes && s.has_mana_changes();
        let changes = ChangeScan::new();
        for (slot, d) in controlled(s, player) {
            if locked(slot, d) {
                continue;
            }
            if let Some((kinds, amount, other, consumed)) =
                source_unless_changed(s, t, player, slot, d, |mana| {
                    live_changes
                        && needs_change_scan(s, t, slot, d, mana)
                        && changes.matches(s, t, slot)
                })
            {
                slots.insert(slot);
                // A source that may also sacrifice itself for mana: its twin class too.
                let alternative = (!consumed)
                    .then(|| sacrifice_alternative(s, t, player, slot, alternatives))
                    .flatten();
                if let Some((kinds, amount)) = alternative {
                    classes.push((kinds, amount, true, Some(s.definition(slot).key())))?;
                }
                let (most, n) = capacity(kinds, amount, alternative);
                let total = if s.has_stacks() {
                    stack_units::<L>(n, s.multiplicity(slot))
                } else {
                    n.into()
                };
                units.add(most, total);
                shares.record(slot, most, total);
                // Sources a plan consumes are a class per card.
                let card = consumed.then(|| s.definition(slot).key());
                let class = (kinds, amount, other, card);
                if other || !classes.iter().any(|&c| c == class) {
                    classes.push(class)?;
                }
            } else if mana_changes && !may_have_rich && can_tap(s, player, slot, d) {
                may_have_rich = may_have_rich_mana(s, t, slot);
            }
        }
        if t.can(Capability::HandMana) {
            hand_funds(s, t, player, &mut units, &mut slots, &mut classes)?;
        }
        Ok(Funds {
            player,
            may_have_rich,
            slots,
            units,
            all: units.groups(),
            shares,
        })
    }

    #[inline]
    pub(super) fn player(&self) -> Seat {
        self.player
    }

    /// Whether the player can pay `cost` with none of `exclude` for no spell, as [`payable`]
    /// does with [`Paying::NOTHING`]. `s` is the state the funds were found in.
    pub(crate) fn pays(
        &self,
        s: &State<L>,
        t: &GameTable,
        cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
        exclude: Bitboard<L::Slot>,
    ) -> bool {
        debug_assert_eq!(cost.x, 0, "X is announced before payment");
        let excluded = exclude & self.slots;
        if excluded.is_empty() {
            return self.all.pays(cost);
        }
        self.without_sources(s, t, excluded).pays(cost)
    }

    #[inline]
    fn without_sources(
        &self,
        s: &State<L>,
        t: &GameTable,
        excluded: Bitboard<L::Slot>,
    ) -> Supply<L> {
        let alternatives = t.can(Capability::SacrificeAlternative);
        // Taken out of one copy in place: each copy of the supply costs a check as much as
        // looking up a source's share.
        let mut units = self.units;
        let mut rest = excluded;
        while let Some(slot) = rest.min(|slot| slot) {
            rest.remove(slot);
            let (kinds, total) = self.shares.of(slot).unwrap_or_else(|| {
                let (kinds, amount) = self.source_capacity(s, t, slot, alternatives);
                let total = if s.has_stacks() {
                    stack_units::<L>(amount, s.multiplicity(slot))
                } else {
                    amount.into()
                };
                (kinds, total)
            });
            units.take(kinds, total);
        }
        units
    }

    /// The contribution lost if `slot` is excluded from a payment using plain sources.
    pub(crate) fn plain_source_capacity(
        &self,
        s: &State<L>,
        t: &GameTable,
        slot: L::Slot,
    ) -> Option<(u8, u8)> {
        self.slots
            .contains(slot)
            .then(|| self.source_capacity(s, t, slot, t.can(Capability::SacrificeAlternative)))
    }

    #[inline]
    fn source_capacity(
        &self,
        s: &State<L>,
        t: &GameTable,
        slot: L::Slot,
        alternatives: bool,
    ) -> (u8, u8) {
        if t.can(Capability::HandMana)
            && let Some(made) = super::hand::makes(s, t, self.player, slot)
        {
            return (made.colors, made.amount);
        }
        let (kinds, amount, _, consumed) =
            source(s, t, self.player, slot, s.derived(slot)).expect("a source");
        let alternative = (!consumed)
            .then(|| sacrifice_alternative(s, t, self.player, slot, alternatives))
            .flatten();
        capacity(kinds, amount, alternative)
    }

    /// Whether the card in `slot` is one of the sources, a card whose mana ability works in a
    /// hand (`mana::hand`): then the checks of casting it pay without it, as it is on the
    /// stack before its cost is paid (see CR 601.2a).
    #[inline]
    pub(crate) fn has_source(&self, slot: L::Slot) -> bool {
        self.slots.contains(slot)
    }

    /// Whether the player can pay `cost` with none of `exclude` for what `paying` is for:
    /// [`Funds::pays`], or, where that fails for a spell in a game whose cards make restricted
    /// mana, [`Funds::pays_restricted`], or, where both fail in a game whose cards have priced
    /// mana abilities or products of several terms, the rich path's answer
    /// (`mana::rich::pays`). Restricted mana and those sources only add to what pays.
    #[inline]
    pub fn pays_for(
        &self,
        s: &State<L>,
        t: &GameTable,
        cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
        exclude: Bitboard<L::Slot>,
        paying: Paying<L>,
    ) -> bool {
        self.pays(s, t, cost, exclude)
            || (paying.reads_restrictions(t) && self.pays_restricted(s, t, cost, exclude, paying))
            || (self.may_have_rich
                && super::rich::pays(self, s, t, cost, exclude, paying, Outlets::Count))
    }

    /// [`Funds::pays_for`] for a payment that offers no outlet (a mana ability whose cost
    /// sacrifices or taps another permanent): paying to attack, turning a permanent face up and
    /// paying a mana ability's price at priority are paid by plans or by hand from sources and
    /// floating mana only, so mana an outlet would add must not make such a cost payable.
    #[inline]
    pub(crate) fn pays_without_outlets(
        &self,
        s: &State<L>,
        t: &GameTable,
        cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
        exclude: Bitboard<L::Slot>,
        paying: Paying<L>,
    ) -> bool {
        self.pays(s, t, cost, exclude)
            || (paying.reads_restrictions(t) && self.pays_restricted(s, t, cost, exclude, paying))
            || (self.may_have_rich
                && super::rich::pays(self, s, t, cost, exclude, paying, Outlets::Skip))
    }

    /// Checks rich sources for a spell after the plain check failed. When the game has no
    /// restricted mana, the same source classes apply for every spell in the decision.
    #[cold]
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn pays_casting(
        &self,
        s: &State<L>,
        t: &GameTable,
        cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
        slot: L::Slot,
        face: crate::card::FaceIx,
        cached: &CastingSources<L>,
    ) -> bool {
        if !self.may_have_rich {
            return false;
        }
        if t.can(Capability::RemembersMana) {
            let paying = Paying::casting(s, t, slot, face);
            return self.pays_for(s, t, cost, Bitboard::EMPTY, paying);
        }
        let none = Bitboard::EMPTY;
        if !super::rich::out_of_reach(self, s, t, cost, none, Paying::NOTHING) {
            let sources = cached.get_or_init(|| {
                Sources::of(s, t, self.player, none, Paying::NOTHING)
                    .ok()
                    .map(Box::new)
            });
            // The payment's own scan widens if the sources don't fit in the layout.
            if sources.as_ref().is_none_or(|sources| {
                super::rich::pays_with_sources(s, self.player, cost, sources).unwrap_or(true)
            }) {
                return true;
            }
        }
        t.can(Capability::PricedMana)
            && super::rich::pays_through_outlets(s, t, self.player, cost, none, Paying::NOTHING)
                .unwrap_or(true)
    }

    /// [`Funds::pays`] for a spell, in a game whose cards make restricted mana: a source of
    /// restricted mana the spell's restriction accepts is one unit of the kinds of either of
    /// its mana abilities, and the mana that remembers in the pool that it accepts adds its
    /// units.
    #[cold]
    #[inline(never)]
    pub(crate) fn pays_restricted(
        &self,
        s: &State<L>,
        t: &GameTable,
        cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
        exclude: Bitboard<L::Slot>,
        paying: Paying<L>,
    ) -> bool {
        // More sources of restricted mana than a [`Small`] payment holds: say it may be paid,
        // so that the payment's own scan finds the layout `Full` and the game goes on in
        // `Large`.
        let Ok(restricted) = remembered::restricted_sources(s, t, self.player) else {
            return true;
        };
        self.pays_restricted_with(s, t, cost, exclude, paying, restricted.as_slice())
    }

    /// [`Funds::pays_restricted`] with the player's restricted sources already found for this
    /// decision.
    #[cold]
    #[inline(never)]
    pub(crate) fn pays_restricted_with(
        &self,
        s: &State<L>,
        t: &GameTable,
        cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
        exclude: Bitboard<L::Slot>,
        paying: Paying<L>,
        restricted: &[remembered::Restricted<L>],
    ) -> bool {
        let entries = remembered::accepted_entries(s, t, self.player, paying);
        let any_source = restricted
            .iter()
            .any(|r| !exclude.contains(r.slot) && paying.accepts(t, r.restriction, r.chosen_type));
        if !any_source && entries.is_empty() {
            return false;
        }
        let mut either = Vec::new();
        let units = self.restricted_units(s, t, exclude, paying, restricted, Some(&mut either));
        if either.is_empty() {
            units.pays(cost)
        } else {
            units.pays_with_either(&either, cost)
        }
    }

    /// The units of [`Funds::pays_restricted_with`]: the pool and the sources but `exclude`,
    /// with the restricted sources and the mana that remembers that `paying` accepts. With
    /// `either`, a restricted source whose two mana abilities [`capacity`] cannot count
    /// together goes there instead.
    fn restricted_units(
        &self,
        s: &State<L>,
        t: &GameTable,
        exclude: Bitboard<L::Slot>,
        paying: Paying<L>,
        restricted: &[remembered::Restricted<L>],
        mut either: Option<&mut Vec<Either>>,
    ) -> Supply<L> {
        let entries = remembered::accepted_entries(s, t, self.player, paying);
        let mut u = self.without_sources(s, t, exclude & self.slots);
        for r in restricted {
            if exclude.contains(r.slot) || !paying.accepts(t, r.restriction, r.chosen_type) {
                continue;
            }
            match self.plain_source_capacity(s, t, r.slot) {
                // Tapped for either ability, it makes the most the two can say together.
                Some((kinds, 1)) => {
                    u.take(kinds, 1_u8.into());
                    if let Some(either) = either.as_deref_mut()
                        && kinds != r.kinds
                        && r.amount != 1
                    {
                        either.push(Either {
                            a: (r.kinds, r.amount),
                            b: (kinds, 1),
                            count: 1,
                        });
                        continue;
                    }
                    let (kinds, amount) =
                        super::sources::capacity(r.kinds, r.amount, Some((kinds, 1)));
                    u.add(kinds, amount.into());
                }
                _ => u.add(r.kinds, r.amount.into()),
            }
        }
        for &(_, kind, _) in entries.iter() {
            u.add(1 << kind, 1_u8.into());
        }
        u
    }

    /// Builds the supply once when none of `objects` makes mana and all available mana is
    /// plain. With a source that can pay either way, use [`Funds::pays_with_objects`].
    pub(crate) fn with_free_substitutes(
        &self,
        t: &GameTable,
        objects: Bitboard<L::Slot>,
        kinds: impl Fn(L::Slot) -> u8,
    ) -> Option<FreeSubstitutes<L>> {
        if self.may_have_rich
            || t.can(Capability::RemembersMana)
            || !(objects & self.slots).is_empty()
        {
            return None;
        }
        Some(FreeSubstitutes(objects.fold(self.units, |mut u, slot| {
            u.add(kinds(slot), 1_u8.into());
            u
        })))
    }

    /// Whether the player can pay `cost` for what `paying` is for, with none of `exclude`,
    /// tapping any of `objects` rather than paying one mana each (convoke, see CR 702.51a;
    /// improvise, see CR 702.126a). `kinds` gives the kinds of mana an object may pay that way, a
    /// bit per [`crate::card::ManaColor`]: a creature's colors for convoke, none (generic
    /// mana only) for a colorless creature or for improvise's artifacts. No object pays a {C}
    /// symbol, since none of them is colorless mana.
    ///
    /// An object that is no mana source is one more unit of its kinds. One that is a plain
    /// source of one mana is one unit of its mana's kinds or its own, since it either taps
    /// for mana or pays in its place, never both (see [CR 118.3]: "a permanent that's
    /// already tapped can't be tapped to pay a cost"). Any other source, one that makes more than one
    /// mana, may sacrifice itself for a different amount, or makes restricted mana, is tried
    /// both ways. Past [`BOTH_WAYS`] of those, the rest count as mana sources only, so that
    /// the answer may say no to a cost a payment could make, never yes to one it cannot. Where
    /// that says no in a game whose cards have priced mana abilities or change mana abilities,
    /// the rich path answers (`mana::rich::pays_with_objects`).
    ///
    /// [CR 118.3]: https://yawgatog.com/resources/magic-rules/#R1183
    #[cold]
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn pays_with_objects(
        &self,
        s: &State<L>,
        t: &GameTable,
        cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
        exclude: Bitboard<L::Slot>,
        paying: Paying<L>,
        objects: Bitboard<L::Slot>,
        kinds: impl Fn(L::Slot) -> u8,
    ) -> bool {
        // More restricted sources than a small layout holds: the payment's own scan finds
        // the layout full, and the game goes on in a larger one. In a game whose cards make
        // no restricted mana the list is empty.
        let Ok(restricted) = remembered::restricted_sources(s, t, self.player) else {
            return true;
        };
        let reads = paying.reads_restrictions(t);
        let restricted = restricted.as_slice();
        let accepted = |slot: L::Slot| {
            reads
                && restricted
                    .iter()
                    .any(|r| r.slot == slot && paying.accepts(t, r.restriction, r.chosen_type))
        };
        let alternatives = t.can(Capability::SacrificeAlternative);
        let objects = objects & !exclude;
        // Objects that are one unit of their own kinds or of their mana's: a plain source of
        // one mana, which makes the same mana whether or not a sacrifice alternative is
        // counted (a consumed source has none).
        let merged = objects.filter(|slot| {
            self.slots.contains(slot)
                && !accepted(slot)
                && matches!(
                    source(s, t, self.player, slot, s.derived(slot)),
                    Some((_, 1, _, consumed))
                        if consumed
                            || sacrifice_alternative(s, t, self.player, slot, alternatives)
                                .is_none()
                )
        });
        let free = objects.filter(|slot| !self.slots.contains(slot) && !accepted(slot));
        let both = objects & !merged & !free;
        let (both, len) = both.fold(
            ([(L::Slot::default(), 0u8); BOTH_WAYS], 0usize),
            |(mut list, len), slot| {
                if len < BOTH_WAYS {
                    list[len] = (slot, kinds(slot));
                    (list, len + 1)
                } else {
                    (list, len)
                }
            },
        );
        let both = &both[..len];
        let plain = (0u32..1 << len).any(|tapped| {
            let mut out = exclude;
            for (i, &(slot, _)) in both.iter().enumerate() {
                if tapped & (1 << i) != 0 {
                    out.insert(slot);
                }
            }
            let mut u = if reads {
                self.restricted_units(s, t, out, paying, restricted, None)
            } else {
                self.without_sources(s, t, out & self.slots)
            };
            for (i, &(_, k)) in both.iter().enumerate() {
                if tapped & (1 << i) != 0 {
                    u.add(k, 1_u8.into());
                }
            }
            let u = free.fold(u, |mut u, slot| {
                u.add(kinds(slot), 1_u8.into());
                u
            });
            let u = merged.fold(u, |mut u, slot| {
                let (made, _, _, _) =
                    source(s, t, self.player, slot, s.derived(slot)).expect("a source");
                u.take(made, 1_u8.into());
                u.add(made | kinds(slot), 1_u8.into());
                u
            });
            u.pays(cost)
        });
        // Under Mana Flare, or with priced mana abilities, the units above cannot say what the
        // sources make: the rich path tries the payment in sequence.
        plain
            || (self.may_have_rich
                && super::rich::pays_with_objects(
                    s,
                    t,
                    self.player,
                    cost,
                    exclude,
                    paying,
                    objects,
                    &kinds,
                ))
    }

    /// The untapped sources that can pay for `paying`, including sources without an
    /// unrestricted mana ability. The same source cannot make mana and pay in its place
    /// (see [CR 701.67a]): "you may tap an untapped artifact or creature you control rather than
    /// pay that mana."
    ///
    /// [CR 701.67a]: https://yawgatog.com/resources/magic-rules/#R70167a
    #[inline]
    pub fn sources_for(
        &self,
        s: &State<L>,
        t: &GameTable,
        paying: Paying<L>,
    ) -> Result<Bitboard<L::Slot>, Full> {
        let mut sources = self.slots;
        if paying.reads_restrictions(t) {
            for source in remembered::restricted_sources(s, t, self.player)?.iter() {
                if paying.accepts(t, source.restriction, source.chosen_type) {
                    sources.insert(source.slot);
                }
            }
        }
        Ok(sources)
    }
}

/// The most objects [`Funds::pays_with_objects`] tries both as mana sources and as payment in
/// their place, which is `2^BOTH_WAYS` checks.
const BOTH_WAYS: usize = 10;

/// Whether a payability check counts the mana that outlets could add. Only the payments that
/// offer outlets (casting a spell, activating an ability, and a cost paid while a spell or
/// ability resolves) may count it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outlets {
    Count,
    Skip,
}

/// The mana a stack of `stack` tokens makes, `amount` each, in one count of units. Only a
/// `Large` game holds stacks, and its count is an `i64`, so a stack of any size counts whole.
#[cold]
#[inline(never)]
fn stack_units<L: Layout>(amount: u8, stack: u64) -> L::ManaSupply {
    let total = u64::from(amount).saturating_mul(stack);
    L::ManaSupply::saturating_from_i64(i64::try_from(total).unwrap_or(i64::MAX))
}

/// The payability prefilter: whether `player` can pay `cost` for what `paying` is for at all.
pub fn payable<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    exclude: Bitboard<L::Slot>,
    paying: Paying<L>,
) -> Result<bool, Full> {
    payable_counting(s, t, player, cost, exclude, paying, Outlets::Count)
}

/// [`payable`] for a payment that offers no outlet (see [`Funds::pays_without_outlets`]).
pub(crate) fn payable_without_outlets<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    exclude: Bitboard<L::Slot>,
    paying: Paying<L>,
) -> Result<bool, Full> {
    payable_counting(s, t, player, cost, exclude, paying, Outlets::Skip)
}

fn payable_counting<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    exclude: Bitboard<L::Slot>,
    paying: Paying<L>,
    outlets: Outlets,
) -> Result<bool, Full> {
    let sources = Sources::of(s, t, player, exclude, paying)?;
    let pool = s.player(player).mana().amounts();
    if sources.pays(pool, &Table::filled(0), cost) {
        return Ok(true);
    }
    if !t.can_either(Capability::PricedMana, Capability::ManaChanges) {
        return Ok(false);
    }
    Ok(super::rich::pays_with_sources(s, player, cost, &sources)?
        || (outlets == Outlets::Count
            && t.can(Capability::PricedMana)
            && super::rich::pays_through_outlets(s, t, player, cost, exclude, paying)?))
}

/// The most of `phyrexian` Phyrexian symbols `player` can pay with 2 life each, which the
/// checks of a cost with them try one by one, each with the rest of the cost paid with mana
/// (see
/// [CR 107.4f]): "A Phyrexian mana symbol represents a cost that can be paid either with one
/// mana of its color or by paying 2 life." Life is paid only if the player has as much (see CR 119.4), so
/// a player with 1 life pays none.
///
/// [CR 107.4f]: https://yawgatog.com/resources/magic-rules/#R1074f
pub(crate) fn life_symbols<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    phyrexian: u8,
) -> u8 {
    (0..=phyrexian)
        .rev()
        .find(|&n| crate::game::life::can_pay(s, t, player, 2 * n))
        .unwrap_or(0)
}

/// Pays one unit toward `remaining`: a colored or colorless symbol of its kind if one is
/// left, then a hybrid symbol with a half of its kind, generic mana otherwise. Paying a symbol
/// of the unit's own kind first is never worse, and a hybrid symbol before generic mana
/// neither: generic mana takes any unit. Between two hybrid pairs that share the kind, it pays
/// the first in [`crate::card::Hybrid::PAIRS`] order.
pub(crate) fn pay_unit<N: UnsignedNumber, S: SymbolCount>(
    remaining: &mut ManaCost<N, S>,
    kind: usize,
) {
    if remaining.symbols[kind] != S::NO_SYMBOLS {
        remaining.symbols[kind] -= S::from(1);
    } else if let Some(pair) = hybrid_pair(*remaining, kind) {
        remaining.hybrid = remaining.hybrid.without_one(pair);
    } else {
        debug_assert!(!remaining.generic.is_zero());
        remaining.generic -= N::ONE;
    }
}

/// Whether a unit of `kind` can pay part of `remaining`.
pub(crate) fn helps<S: SymbolCount>(
    remaining: ManaCost<impl UnsignedNumber, S>,
    kind: usize,
) -> bool {
    remaining.symbols[kind] != S::NO_SYMBOLS
        || !remaining.generic.is_zero()
        || hybrid_pair(remaining, kind).is_some()
}

/// The first hybrid pair of `remaining` with a half of `kind` (see CR 107.4e).
#[inline]
fn hybrid_pair(
    remaining: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    kind: usize,
) -> Option<u8> {
    if remaining.hybrid.is_empty() {
        None
    } else {
        first_pair_with(remaining.hybrid, kind)
    }
}

/// [`hybrid_pair`] of a cost with hybrid symbols, out of line.
#[cold]
#[inline(never)]
fn first_pair_with(hybrid: impl vellum_card::mana::HybridCounts, kind: usize) -> Option<u8> {
    hybrid
        .pairs()
        .map(|(pair, _)| pair)
        .find(|&pair| pair & (1 << kind) != 0)
}
