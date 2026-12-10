//! What the layers have made of the permanents so far, as a static ability's "as long as"
//! reads it.
//!
//! Implements: none. The interface the rules implement over their layer results.

use vellum_card::Filter;

use super::GraveyardScope;
use crate::ids::Seat;

/// What the layers have made of the permanents so far, for a condition that reads it
/// ([`reads_results`](super::reads_results)): the rules implement it over the results of the layers before the
/// one the condition's effect applies in.
pub trait LayerResults {
    /// Whether the permanent with the ability passes `filter`.
    fn is(&self, filter: Filter) -> bool;
    /// Whether any permanent passes `filter` for the controller of the permanent with the ability.
    fn any(&self, filter: Filter) -> bool {
        self.count(filter) != 0
    }

    /// The number of permanents that pass `filter`, read for the controller of the
    /// permanent with the ability.
    fn count(&self, filter: Filter) -> usize;
    fn own_hand(&self) -> u32;

    /// The controller of the permanent with the ability as the layers so far left it: after
    /// layer 2, the player who controls it (see [CR 109.5]): "For a static ability, this is
    /// the current controller of the object it's on."
    ///
    /// [CR 109.5]: https://yawgatog.com/resources/magic-rules/#R1095
    fn you(&self) -> Seat;

    /// The cards in this permanent's controller's graveyard that pass the filter.
    fn own_graveyard_cards(&self, filter: Filter) -> usize;

    /// The number of distinct card types in the named graveyards.
    fn graveyard_types(&self, scope: GraveyardScope) -> usize;

    /// The number of different powers among the permanents that pass `filter`, read for the
    /// controller of the permanent with the ability ([`vellum_card::Amount::DifferentPowers`]).
    /// Only a condition read after every layer has applied asks it.
    fn different_powers(&self, filter: Filter) -> usize;

    /// The devotion to `colors` of the controller of the permanent with the ability (see
    /// CR 700.5): the mana symbols of those colors in the mana costs of the permanents they
    /// control after layer 2, read from those costs after copy effects, layer 1 (see
    /// CR 700.5a: "A player's devotion to each color and combination of colors ... is
    /// calculated after considering any copy, control, or text-changing effects but before any
    /// other effects that modify the characteristics of permanents.").
    fn devotion(&self, colors: vellum_card::Colors) -> u32;
}

/// No layer results, for a condition that reads none: what a caller passes [`holds`](super::holds) for a
/// condition [`reads_results`](super::reads_results) says no to.
pub struct NoResults;

impl LayerResults for NoResults {
    fn is(&self, _: Filter) -> bool {
        unreachable!("a condition that reads the layer results is read as they apply")
    }

    fn own_hand(&self) -> u32 {
        unreachable!("the controller is known when the layer applies")
    }

    fn you(&self) -> Seat {
        unreachable!("the controller is known when the layer applies")
    }

    fn own_graveyard_cards(&self, _: Filter) -> usize {
        unreachable!("graveyard cards are counted as the layer applies")
    }

    fn graveyard_types(&self, _: GraveyardScope) -> usize {
        unreachable!("graveyard types are counted as the layer applies")
    }

    fn different_powers(&self, _: Filter) -> usize {
        unreachable!("powers are read after the layers apply")
    }

    fn devotion(&self, _: vellum_card::Colors) -> u32 {
        unreachable!("devotion is counted as the layer applies")
    }

    fn count(&self, _: Filter) -> usize {
        unreachable!("a condition that reads the layer results is read as they apply")
    }
}
