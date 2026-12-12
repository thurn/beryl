//! An opening for a static ability that makes other sources' activated abilities cost less
//! (`Governed::AbilityCosts`): player 0 activates an artifact's ability under it.

use vellum_card::CardDef;
use vellum_scenario::{Action, P0};

use super::Opening;
use crate::derive::play::Stimulus;
use crate::derive::position::Place;
use crate::names;

/// Player 0 activates Jayemdae Tome's "{4}, {T}: Draw a card", whose generic mana the
/// reduction takes off. With `attach`, they first cast the card from hand on the Tome, as
/// an Aura that names "enchanted artifact". Four Islands pay for the reduced ability, and
/// for the Aura's {U}{U} before it.
pub(super) fn activate_reduced(def: &'static CardDef, place: Place, attach: bool) -> Opening {
    const TOME: &str = names::JAYEMDAE_TOME;
    let place = if attach { Place::Hand } else { place };
    let mut out = Opening::new(def, place, "activate an artifact's ability for less");
    out.permanent(P0, TOME);
    out.admit(def, TOME);
    for _ in 0..4 {
        out.permanent(P0, names::ISLAND);
    }
    if attach {
        out.cast(def, P0, def.name);
        out.aim(P0, TOME);
    }
    out.stimuli
        .push(Stimulus::Try(Action::activate(P0, TOME, 0)));
    out
}
