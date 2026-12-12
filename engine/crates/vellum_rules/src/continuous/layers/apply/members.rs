//! Which permanents a static ability's continuous effect applies to as its layer applies,
//! and whether its "as long as" holds, read against the layer results so far.
//!
//! Implements: none. Finds the members for the layer effects in the parent module.

use vellum_kernel::derive::Rederive;
use vellum_kernel::static_ability::{self, GraveyardScope, LayerResults, NoResults};

use vellum_card::Words;

use super::Reader;
use super::filtering::{self, passes};
use crate::bitboard::Bitboard;
use crate::card::Objects;
use crate::filter::Filter;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::Derived;
use crate::table::GameTable;

/// The permanents `ability`, a static ability of the permanent at battlefield position `at`,
/// applies to now, or none if its "as long as" does not hold. Both
/// are read against the layer results so far ([CR 611.3a]): "A continuous effect generated
/// by a static ability isn't 'locked in'; it applies at any given moment to whatever its
/// text indicates." So "creatures you control" are the permanents that are creatures and
/// controlled by the ability's controller after layers 2 to 6 have applied, when the effect
/// applies in layer 7c ([CR 613.1]): "all applicable continuous effects are applied in a
/// series of layers".
///
/// "You" is the controller of the permanent with the ability as the layers so far left it
/// (see [CR 109.5]): "For a static ability, this is the current controller of the object it's
/// on."
///
/// [CR 611.3a]: https://yawgatog.com/resources/magic-rules/#R6113a
/// [CR 613.1]: https://yawgatog.com/resources/magic-rules/#R6131
/// [CR 109.5]: https://yawgatog.com/resources/magic-rules/#R1095
pub(in crate::continuous::layers) fn static_members<L: Layout>(
    s: &Rederive<'_, L>,
    t: &GameTable,
    at: usize,
    ability: &'static vellum_card::Ability,
    words: Words,
) -> Bitboard<L::Slot> {
    let slot = s.battlefield()[at];
    let Some(spec) = ability.layer() else {
        unreachable!("the recompute lists the static abilities that have a layer effect");
    };
    let so_far = SoFar {
        s,
        t,
        at,
        by: Reader {
            you: s.rows()[at].controller,
            words,
            at: Some(at),
        },
    };
    if spec
        .condition
        .as_ref()
        .is_some_and(|condition| !static_ability::holds(s, at, condition, &so_far))
    {
        return Bitboard::EMPTY;
    }
    let members = match spec.affected {
        Objects::This => Bitboard::single(slot),
        Objects::AttachedTo => s
            .object(slot)
            .attached_to()
            .filter(|&a| s.battlefield_position(a).is_some())
            .map_or(Bitboard::EMPTY, Bitboard::single),
        // Soulbond's "each of those creatures": this permanent and the creature it is paired
        // with, read against the layer results so far (see CR 702.95e).
        Objects::Pair => {
            let mut pair = Bitboard::single(slot);
            if let Some(other) = s.paired_with_in(slot, s.rows()) {
                pair.insert(other);
            }
            pair
        }
        Objects::All { filter, .. } | Objects::Everywhere(filter) => so_far.select(filter),
        // "Each other": never the permanent with the ability, whatever it has become.
        Objects::Other(&Objects::All { filter, .. }) => {
            let mut members = so_far.select(filter);
            members.remove(slot);
            members
        }
        Objects::Other(_)
        | Objects::Target(_)
        | Objects::Those
        | Objects::Each
        | Objects::LastOfThose
        | Objects::TriggeredOn
        | Objects::TriggeredOnIn(_)
        | Objects::Carried
        | Objects::CarriedYouControl
        | Objects::ExiledWithThis
        | Objects::LibraryTop { .. }
        | Objects::Matching(..)
        | Objects::ExceptThose(_)
        | Objects::PutOntoBattlefieldWithThis
        | Objects::Convoked
        | Objects::DrawnThisTurn(_)
        | Objects::InZoneOf { .. }
        | Objects::CardsIn { .. }
        | Objects::Paid(_) => {
            unreachable!("the card table refuses a static ability on any other set")
        }
    };
    if !members.is_empty() {
        crate::coverage::hit(ability);
    }
    members
}

/// The permanents `ability`, a static ability of an emblem `holder` has, applies to now:
/// those its filter accepts, read against the layer results so far as [`static_members`]
/// reads them, with "you" the emblem's holder. The card table accepts an emblem's ability
/// only with a filter over the battlefield and no "as long as"
/// (`vellum_kernel::static_ability::check_emblem`), so nothing here reads the ability's own
/// object, which an emblem is not.
pub(in crate::continuous::layers) fn emblem_members<L: Layout>(
    s: &Rederive<'_, L>,
    t: &GameTable,
    holder: Seat,
    ability: &'static vellum_card::Ability,
) -> Bitboard<L::Slot> {
    let Some(vellum_card::LayerSpec {
        affected: Objects::All { filter, .. },
        condition: None,
        ..
    }) = ability.layer()
    else {
        unreachable!("the card table refuses an emblem's static ability on any other set");
    };
    let so_far = SoFar {
        s,
        t,
        // Read only by an "as long as", which an emblem's ability has none of.
        at: 0,
        by: Reader {
            you: holder,
            words: Words::NONE,
            at: None,
        },
    };
    let members = so_far.select(*filter);
    if !members.is_empty() {
        crate::coverage::hit(ability);
    }
    members
}

/// Whether a static ability's "as long as" holds, for one that reads only what the layers
/// start from ([`static_ability::reads_results`] says no): the same before and after they
/// run, so read as the recompute lists the ability.
pub(in crate::continuous::layers) fn holds_from_base<L: Layout>(
    s: &Rederive<'_, L>,
    at: usize,
    condition: &vellum_card::Condition,
) -> bool {
    static_ability::holds(s, at, condition, &NoResults)
}

/// Whether the condition of a player rule holds after all layers have applied (see CR 613.11).
#[cold]
#[inline(never)]
pub(in crate::continuous::layers) fn holds_after_layers<L: Layout>(
    s: &Rederive<'_, L>,
    t: &GameTable,
    at: usize,
    condition: &vellum_card::Condition,
) -> bool {
    let results = SoFar {
        s,
        t,
        at,
        by: Reader {
            you: s.rows()[at].controller,
            words: s.words_of(s.battlefield()[at]),
            at: Some(at),
        },
    };
    static_ability::holds(s, at, condition, &results)
}

/// The layer results so far, read for the static ability of the permanent at position `at`
/// by `by`.
struct SoFar<'r, 'a, L: Layout> {
    s: &'r Rederive<'a, L>,
    t: &'r GameTable,
    at: usize,
    by: Reader,
}

impl<L: Layout> SoFar<'_, '_, L> {
    fn passes_at(&self, filter: Filter, i: usize) -> bool {
        passes(self.s, self.t, filter, i, self.by)
    }

    /// The permanents that pass `filter`. Resolve a subtype word once for the whole
    /// battlefield so each permanent only tests its subtype bits.
    fn select(&self, filter: Filter) -> Bitboard<L::Slot> {
        match filter {
            Filter::SubtypeWord(word) => {
                let has = self.t.subtypes().has(word.read(&self.by.words));
                self.select_rows(|row| has.of(row.subtypes))
            }
            Filter::Types(types) => self.select_rows(|row| row.types.intersects(types)),
            Filter::Supertypes(supertypes) => {
                self.select_rows(|row| row.supertypes.intersects(supertypes))
            }
            // "Nonbasic" and "noncreature" read one row each, as [`passes`] does.
            Filter::Not(&Filter::Supertypes(supertypes)) => {
                self.select_rows(|row| !row.supertypes.intersects(supertypes))
            }
            Filter::Not(&Filter::Types(types)) => {
                self.select_rows(|row| !row.types.intersects(types))
            }
            Filter::All(
                [Filter::Types(types), Filter::SubtypeWord(word)]
                | [Filter::SubtypeWord(word), Filter::Types(types)],
            ) => {
                let has = self.t.subtypes().has(word.read(&self.by.words));
                self.select_rows(|row| row.types.intersects(*types) && has.of(row.subtypes))
            }
            Filter::All(filters) => match filters.split_first() {
                Some((&first, rest)) => rest.iter().fold(self.select(first), |members, &f| {
                    if members.is_empty() {
                        members
                    } else {
                        members & self.select(f)
                    }
                }),
                None => self.select_rows(|_| true),
            },
            Filter::Any
            | Filter::Keywords(_)
            | Filter::ColorWords(_)
            | Filter::Colorless
            | Filter::Colored
            | Filter::Whose(_)
            | Filter::Owned(_)
            | Filter::Tapped
            | Filter::EnteredThisTurn
            | Filter::AttackedThisTurn
            | Filter::WithCounter(_)
            | Filter::Token
            | Filter::Commander
            | Filter::Named(_)
            | Filter::ManaValueAtMost(_)
            | Filter::ManaCostIs(_)
            | Filter::PowerAtMost(_)
            | Filter::PowerAtLeast(_)
            | Filter::ToughnessAtMost(_)
            | Filter::ManaValueAtMostX
            | Filter::ManaValueAtMostPower
            | Filter::PowerLessThanThis
            | Filter::Renowned
            | Filter::Unpaired
            | Filter::RingBearer(_)
            | Filter::FaceDown
            | Filter::Saddled
            | Filter::ManaValueIs(_)
            | Filter::ManaValueGreaterThan(_)
            | Filter::ManaValueAtMostOf(_)
            | Filter::SameNameAs(_)
            | Filter::HasChosenName
            | Filter::Not(_)
            | Filter::AnyOf(_)
            | Filter::InZone(_)
            | Filter::Attacking
            | Filter::Unblocked => self
                .s
                .battlefield()
                .iter()
                .copied()
                .enumerate()
                .filter_map(|(i, slot)| self.passes_at(filter, i).then_some(slot))
                .collect(),
        }
    }

    fn select_rows(&self, matches: impl Fn(&Derived<L>) -> bool) -> Bitboard<L::Slot> {
        self.s
            .battlefield()
            .iter()
            .copied()
            .zip(self.s.rows())
            .filter_map(|(slot, row)| matches(row).then_some(slot))
            .collect()
    }
}

impl<L: Layout> LayerResults for SoFar<'_, '_, L> {
    fn is(&self, filter: Filter) -> bool {
        self.passes_at(filter, self.at)
    }

    fn own_hand(&self) -> u32 {
        self.s.hand_size(self.by.you)
    }

    fn you(&self) -> Seat {
        self.by.you
    }

    fn own_graveyard_cards(&self, filter: Filter) -> usize {
        if let Filter::Types(types) = filter {
            self.s.graveyard_cards_of_types(self.t, self.by.you, types)
        } else {
            self.s
                .cards_in_graveyard_scope(GraveyardScope::Controller, Some(self.by.you))
        }
    }

    fn graveyard_types(&self, scope: GraveyardScope) -> usize {
        self.s
            .card_types_in_graveyard_scope(self.t, scope, Some(self.by.you))
    }

    fn any(&self, filter: Filter) -> bool {
        filtering::any(self.s, self.t, filter, self.by)
    }

    fn different_powers(&self, filter: Filter) -> usize {
        let rows = self.s.rows();
        let at = |slot| self.s.battlefield_position(slot).expect("a permanent");
        crate::interpret::party::different_powers::<L, _>(self.select(filter), |slot| {
            rows[at(slot)].power
        })
    }

    fn devotion(&self, colors: crate::card::Colors) -> u32 {
        let devotion = super::devotion(self.s, self.t, colors, self.by.you);
        u32::try_from(devotion).unwrap_or(u32::MAX)
    }

    fn count(&self, filter: Filter) -> usize {
        if !self.s.has_stacks() {
            return (0..self.s.battlefield().len())
                .filter(|&i| self.passes_at(filter, i))
                .count();
        }
        let battlefield = self.s.battlefield();
        (0..battlefield.len())
            .filter(|&i| self.passes_at(filter, i))
            .fold(0usize, |acc, i| {
                let mult =
                    usize::try_from(self.s.multiplicity(battlefield[i])).unwrap_or(usize::MAX);
                acc.saturating_add(mult)
            })
    }
}
