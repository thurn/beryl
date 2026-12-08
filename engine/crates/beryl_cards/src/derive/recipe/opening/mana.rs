//! Opening positions for mana production replacements.

use beryl_card::{AbilityKind, CardDef, Cost, Filter, Types};
use beryl_engine::Zone;
use beryl_scenario::{Action, P0};

use super::{Opening, matches};
use crate::CARDS;
use crate::derive::play::Stimulus;
use crate::derive::position::Place;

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
