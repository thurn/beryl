//! Opening positions for mana abilities and mana production replacements.

use vellum_card::{AbilityKind, CardDef, Cost, Filter, Kinds, Term, Types};
use vellum_engine::Zone;
use vellum_scenario::{Action, P0};

use super::{Opening, matches};
use crate::CARDS;
use crate::derive::play::Stimulus;
use crate::derive::position::Place;

/// Try a priced mana ability with several outputs directly. A spell's payment
/// may use a free ability of the same source and never reach the priced one.
pub(in crate::derive) fn priced_mana_openings(def: &'static CardDef) -> Vec<Opening> {
    let mut openings = Vec::new();
    for place in Place::of(def) {
        let Place::Battlefield(face) = place else {
            continue;
        };
        for (index, ability) in def.face(face).abilities.iter().enumerate() {
            if ability.kind() != AbilityKind::Mana
                || ability.cost().mana.is_zero()
                || !matches!(
                    ability.product(),
                    [Term { kinds: Kinds::Fixed(colors), .. }] if colors.count_ones() > 1
                )
            {
                continue;
            }
            let mut opening = Opening::new(def, place, format!("tap ability {index} for mana"));
            let index = u8::try_from(index).expect("a face has fewer than 256 abilities");
            opening
                .stimuli
                .push(Stimulus::Try(Action::activate(P0, def.name, index)));
            openings.push(opening);
        }
    }
    openings
}

pub(super) fn threshold_replacement(
    def: &'static CardDef,
    place: Place,
    filter: Filter,
    minimum: u8,
) -> Option<Opening> {
    let (land, ability) = CARDS.cards().iter().copied().find_map(|land| {
        if land.name == def.name
            || !land.front().types.contains(Types::LAND)
            || !matches(filter, land, P0, Zone::Battlefield)
        {
            return None;
        }
        land.front()
            .abilities
            .iter()
            .enumerate()
            .find(|(_, ability)| {
                ability.kind() == AbilityKind::Mana
                    && ability.cost() == &Cost::TAP
                    && ability.produces().amount >= minimum
                    && ability.produces().colors.is_power_of_two()
            })
            .map(|(index, _)| (land.name, index))
    })?;
    let mut out = Opening::new(
        def,
        place,
        "tap a land that makes enough mana to be replaced",
    );
    out.permanent(P0, land);
    out.admit(def, land);
    out.stimuli.push(Stimulus::Try(Action::activate(
        P0,
        land,
        u8::try_from(ability).ok()?,
    )));
    Some(out)
}
