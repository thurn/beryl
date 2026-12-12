//! The objects that qualify for parts of casting and activation costs.
//!
//! Implements: none. Reads cost filters for the rules declared by the parent module.

use crate::bitboard::Bitboard;
use crate::card::{Chosen, CostAction, Measure, Purpose, Words};
use crate::filter::Evaluate;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::CounterKind;
use crate::state::{State, Zone, ZoneKey};
use crate::table::GameTable;

/// The objects `player` may pay a part with: of those in the part's zone that are the
/// player's, the ones its filter accepts, without `itself`, the object the cost is on, where
/// the part says "other". A spell is never among them: its caster moves it to the stack
/// before paying (CR 601.2a), so it can't pay for itself.
///
/// On the battlefield they are permanents the player controls, and untapped ones for a part
/// that taps them ([CR 118.3](https://yawgatog.com/resources/magic-rules/#R1183): "a
/// permanent that's already tapped can't be tapped to pay a cost"). Summoning sickness doesn't
/// stop them: tapping them is a cost of this ability, not an ability of theirs with {T}
/// (see CR 302.6). Elsewhere they are cards
/// (see [CR 111.6](https://yawgatog.com/resources/magic-rules/#R1116): "A token isn't a card"): a
/// sacrificed token remains in a graveyard until state-based actions are checked.
pub(crate) fn candidates<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    itself: L::Slot,
    action: CostAction,
    chosen: &Chosen,
) -> Bitboard<L::Slot> {
    candidates_through(s, t, player, itself, action, chosen, s.words_of(itself))
}

/// The candidates for a cost read through its ability's word map.
pub(crate) fn candidates_through<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    itself: L::Slot,
    action: CostAction,
    chosen: &Chosen,
    words: Words,
) -> Bitboard<L::Slot> {
    match chosen.zone {
        Zone::Battlefield => s
            .battlefield()
            .iter()
            .copied()
            .filter(|&slot| {
                !(chosen.other && slot == itself)
                    && s.controller(slot) == player
                    && chosen.filter.matches(s, t, slot, player, &words)
                    && !(action == CostAction::Tap && s.object(slot).is_tapped())
            })
            .collect(),
        // The command zone keeps its own set, not one for each owner.
        Zone::Command => (s.in_zone(Zone::Command) & s.commanders_of(player))
            .filter(|slot| slot != itself && chosen.filter.matches(s, t, slot, player, &words)),
        zone @ (Zone::Library
        | Zone::Hand
        | Zone::Graveyard
        | Zone::Exile
        | Zone::Stack
        | Zone::Nowhere
        | Zone::Merged) => {
            let mut cards = s.zone(ZoneKey::Of(player, zone));
            cards.remove(itself);
            cards.filter(|slot| {
                s.card_behind(slot).is_some() && chosen.filter.matches(s, t, slot, player, &words)
            })
        }
    }
}

/// A creature's power counted toward a total; less than 0 counts as 0.
pub(super) fn power_of<L: Layout>(s: &State<L>, slot: L::Slot) -> u64 {
    use vellum_kernel::Number as _;
    s.derived(slot).power.to_i64().max(0).unsigned_abs()
}

/// Whether `player` has the objects to pay a part with
/// ([CR 118.3](https://yawgatog.com/resources/magic-rules/#R1183)): "A player can't pay a
/// cost without having the necessary resources to pay it fully." A part paid rather than
/// generic mana is always payable: its player may pay the mana.
pub(crate) fn payable<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    itself: L::Slot,
    action: CostAction,
    chosen: &Chosen,
) -> bool {
    payable_through(s, t, player, itself, action, chosen, s.words_of(itself))
}

/// Whether a cost read through its ability's word map can be paid.
pub(in crate::casting) fn payable_through<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    itself: L::Slot,
    action: CostAction,
    chosen: &Chosen,
    words: Words,
) -> bool {
    match chosen.measure {
        Measure::Count(n) if chosen.zone != Zone::Battlefield => {
            let mut cards = s.zone(ZoneKey::Of(player, chosen.zone));
            cards.remove(itself);
            cards.at_least(usize::from(n), |slot| {
                s.card_behind(slot).is_some() && chosen.filter.matches(s, t, slot, player, &words)
            })
        }
        Measure::Count(n) | Measure::AtLeast(n) => {
            s.count_objects(candidates_through(
                s, t, player, itself, action, chosen, words,
            )) >= u64::from(n)
        }
        Measure::TotalPower(n) => {
            s.sum_objects(
                candidates_through(s, t, player, itself, action, chosen, words),
                |slot| power_of(s, slot),
            ) >= u64::from(n)
        }
        Measure::CardTypes(n) => super::card_types::payable(
            s,
            t,
            candidates_through(s, t, player, itself, action, chosen, words),
            n,
        ),
        Measure::ForGeneric(_) | Measure::ForMana => true,
    }
}

/// What a player is asked as they choose the objects of a part: the prompts that exist are
/// crew's, a waterbend cost's, delve's and the objects taken by other costs.
pub(crate) fn purpose(action: CostAction, chosen: &Chosen) -> Purpose {
    match (action, chosen.measure) {
        (CostAction::Tap, Measure::TotalPower(_)) => Purpose::Crew,
        (CostAction::Tap, Measure::ForMana) => Purpose::Convoke,
        (CostAction::Tap, Measure::ForGeneric(_))
            if crate::casting::convoke::improvises(action, chosen) =>
        {
            Purpose::Improvise
        }
        (CostAction::Tap, Measure::ForGeneric(_)) => Purpose::Waterbend,
        (CostAction::Exile, Measure::ForGeneric(_)) => Purpose::Delve,
        (CostAction::Exile, Measure::Count(_) | Measure::CardTypes(_)) if chosen.other => {
            Purpose::ExileOtherCost
        }
        (CostAction::Exile, Measure::Count(_) | Measure::CardTypes(_)) => Purpose::ExileCost,
        (CostAction::ReturnToHand, Measure::Count(_)) => Purpose::ReturnToHandCost,
        (CostAction::Sacrifice, Measure::Count(_)) => Purpose::Sacrifice,
        (CostAction::PutCounters(CounterKind::MinusOne, _), Measure::Count(_)) => Purpose::Blight,
        (CostAction::Tap | CostAction::PutCounters(..), Measure::Count(_)) => Purpose::Choose,
        (CostAction::Discard, Measure::Count(_)) => Purpose::Discard,
        _ => unreachable!("the card table refuses a cost the engine cannot pay"),
    }
}
