//! Evaluates filters against the results of the layers applied so far.
//!
//! Implements: none. Filter evaluation for the layer effects in the parent module.

use vellum_kernel::derive::Rederive;

use super::Reader;
use crate::filter::{self, Filter};
use crate::layout::Layout;
use crate::state::{Characteristics, Zone};
use crate::table::GameTable;

/// Whether the permanent at battlefield position `i` passes `filter` using the layer
/// results so far. Layers do not change tapped status or mana value, so read those
/// from the object.
pub(super) fn passes<L: Layout>(
    s: &Rederive<'_, L>,
    t: &GameTable,
    filter: Filter,
    i: usize,
    by: Reader,
) -> bool {
    let d = &s.rows()[i];
    match filter {
        Filter::Any => true,
        Filter::Types(types) => d.types.intersects(types),
        Filter::Supertypes(supertypes) => d.supertypes.intersects(supertypes),
        Filter::SubtypeWord(word) => d.subtypes.contains(t.subtypes(), word.read(&by.words)),
        Filter::ColorWords(colors) => d.colors.intersects(colors.read(&by.words)),
        Filter::Colorless => d.colors.is_empty(),
        Filter::Colored => !d.colors.is_empty(),
        Filter::Whose(players) => filter::is_for(players, d.controller, by.you),
        Filter::Owned(players) => (s.object(s.battlefield()[i]).owner())
            .is_some_and(|o| filter::is_for(players, o, by.you)),
        Filter::Tapped => s.object(s.battlefield()[i]).is_tapped(),
        Filter::WithCounter(kind) => {
            !vellum_kernel::Number::is_zero(s.counters_of(s.battlefield()[i], kind))
        }
        Filter::Token => s.object(s.battlefield()[i]).is_token(),
        Filter::Commander => s.is_commander(s.battlefield()[i]),
        // A name is a copiable value, settled before the layers this function serves.
        Filter::Named(name) => s.definition(s.battlefield()[i]).name(t) == name,
        Filter::ManaValueAtMost(n) => s.mana_value(t, s.battlefield()[i]) <= u64::from(n),
        // A mana cost is a copiable value too.
        Filter::ManaCostIs(costs) => filter::mana_cost_is(s, t, s.battlefield()[i], costs),
        // The layers apply to permanents, which are on the battlefield.
        Filter::InZone(zone) => zone == Zone::Battlefield,
        // The designation is the memo's player's while they control it (see CR 701.54e),
        // the controller layer 2 settled.
        Filter::RingBearer(players) => {
            filter::is_for(players, d.controller, by.you)
                && s.ring_bearer_memo(s.battlefield()[i]) == Some(d.controller)
        }
        Filter::Not(filter) => !passes(s, t, *filter, i, by),
        Filter::All(filters) => filters.iter().all(|&filter| passes(s, t, filter, i, by)),
        Filter::AnyOf(filters) => filters.iter().any(|&filter| passes(s, t, filter, i, by)),
        Filter::ManaValueAtMostX
        | Filter::Keywords(_)
        | Filter::ManaValueAtMostPower
        | Filter::PowerLessThanThis
        | Filter::Renowned
        | Filter::Unpaired
        | Filter::FaceDown
        | Filter::Saddled
        | Filter::ManaValueIs(_)
        | Filter::ManaValueGreaterThan(_)
        | Filter::ManaValueAtMostOf(_)
        | Filter::SameNameAs(_)
        | Filter::HasChosenName
        | Filter::PowerAtMost(_)
        | Filter::PowerAtLeast(_)
        | Filter::ToughnessAtMost(_)
        | Filter::Attacking
        | Filter::Unblocked
        | Filter::EnteredThisTurn
        | Filter::AttackedThisTurn => {
            unreachable!("the card table refuses a filter the layers cannot read")
        }
    }
}

/// Whether any permanent passes `filter` against the layer results so far.
pub(super) fn any<L: Layout>(
    s: &Rederive<'_, L>,
    t: &GameTable,
    filter: Filter,
    by: Reader,
) -> bool {
    // Resolve the subtype word and its mask once for a controller and subtype check.
    if let Filter::All(
        [Filter::SubtypeWord(word), Filter::Whose(players)]
        | [Filter::Whose(players), Filter::SubtypeWord(word)],
    ) = filter
    {
        let has = t.subtypes().has(word.read(&by.words));
        return has.possible()
            && s.rows().iter().any(|row| {
                filter::is_for(players, row.controller, by.you) && has.of(row.subtypes)
            });
    }
    (0..s.battlefield().len()).any(|i| passes(s, t, filter, i, by))
}

/// The characteristics `filter` reads of a permanent's layer results ([`passes`]): whether it
/// is tapped, is a token, its name and its mana value are the object's, which no layer after
/// the first changes.
pub(crate) fn filter_reads(filter: Filter) -> Characteristics {
    match filter {
        Filter::Any
        | Filter::Owned(_)
        | Filter::Tapped
        | Filter::Attacking
        | Filter::Unblocked
        | Filter::EnteredThisTurn
        | Filter::AttackedThisTurn
        | Filter::WithCounter(_)
        | Filter::Token
        | Filter::Commander
        | Filter::Named(_)
        | Filter::ManaValueAtMost(_)
        | Filter::ManaCostIs(_)
        | Filter::ManaValueAtMostX
        | Filter::Keywords(_)
        | Filter::ManaValueAtMostPower
        | Filter::PowerLessThanThis
        | Filter::Renowned
        | Filter::Unpaired
        | Filter::FaceDown
        | Filter::Saddled
        | Filter::ManaValueIs(_)
        | Filter::ManaValueGreaterThan(_)
        | Filter::ManaValueAtMostOf(_)
        | Filter::SameNameAs(_)
        | Filter::HasChosenName
        | Filter::InZone(_) => Characteristics::NONE,
        Filter::Types(_) => Characteristics::TYPES,
        Filter::Supertypes(_) => Characteristics::SUPERTYPES,
        Filter::SubtypeWord(_) => Characteristics::SUBTYPES,
        Filter::ColorWords(_) | Filter::Colorless | Filter::Colored => Characteristics::COLORS,
        Filter::Whose(_) | Filter::RingBearer(_) => Characteristics::CONTROLLER,
        // The card table refuses it in a layer effect ([`passes`]), but these filters would read power or toughness.
        Filter::PowerAtMost(_) | Filter::PowerAtLeast(_) | Filter::ToughnessAtMost(_) => {
            Characteristics::PT
        }
        Filter::Not(filter) => filter_reads(*filter),
        Filter::All(filters) | Filter::AnyOf(filters) => filters
            .iter()
            .fold(Characteristics::NONE, |r, &f| r.union(filter_reads(f))),
    }
}
