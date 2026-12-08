//! Graveyard setups that satisfy the card-type conditions of a scenario.

use beryl_card::{Amount, CardDef, Comparison, Condition, Filter, Objects, Players, Types};
use beryl_engine::Zone;
use beryl_scenario::P0;

use super::{Opening, matches};
use crate::{CARDS, props};

impl Opening {
    /// Add props of different types until the controller's graveyard meets the threshold.
    pub(super) fn graveyard_types(&mut self, def: &CardDef, count: u8) -> bool {
        let mut graveyard = self.start.setup.players[P0.index()].graveyard.to_vec();
        let mut types = graveyard
            .iter()
            .filter_map(|card| CARDS.get(card))
            .fold(Types::NONE, |types, card| types.union(card.front().types));
        for card in props::ALL.iter().filter_map(|prop| CARDS.get(prop.card)) {
            if types.0.count_ones() >= u32::from(count) {
                break;
            }
            let added = card.front().types;
            if card.name != def.name && !types.contains(added) {
                types = types.union(added);
                graveyard.push(card.name);
            }
        }
        if types.0.count_ones() < u32::from(count) {
            return false;
        }
        self.start.setup.players[P0.index()].graveyard = Vec::leak(graveyard);
        true
    }

    /// Put enough qualifying cards in the controller's graveyard for a count threshold.
    pub(super) fn graveyard_cards(
        &mut self,
        def: &CardDef,
        filter: Filter,
        count: u8,
    ) -> Option<()> {
        let eligible = |card: &CardDef| matches(filter, card, P0, Zone::Graveyard);
        let graveyard = self.start.setup.players[P0.index()].graveyard;
        let have = graveyard
            .iter()
            .filter_map(|name| CARDS.get(name))
            .filter(|card| eligible(card))
            .count();
        let missing = usize::from(count).saturating_sub(have);
        if missing != 0 {
            let card = props::ALL
                .iter()
                .filter_map(|prop| CARDS.get(prop.card))
                .find(|card| card.name != def.name && eligible(card))?;
            let mut graveyard = graveyard.to_vec();
            graveyard.resize(graveyard.len() + missing, card.name);
            self.start.setup.players[P0.index()].graveyard = Vec::leak(graveyard);
        }
        Some(())
    }

    /// Add one qualifying card for each count-at-least-one check of your graveyard.
    pub(super) fn dig_graveyard(&mut self, def: &CardDef, condition: &Condition) -> Option<()> {
        let checks = match condition {
            Condition::All(checks) => *checks,
            check => std::slice::from_ref(check),
        };
        let setup = &mut self.start.setup.players[P0.index()];
        let mut graveyard = setup.graveyard.to_vec();
        for check in checks {
            let Condition::Compare(Amount::Count(objects), Comparison::AtLeast, Amount::Fixed(1)) =
                *check
            else {
                return None;
            };
            let (Objects::InZoneOf {
                zone: Zone::Graveyard,
                players: Players::You,
                filter,
            }
            | Objects::Matching(
                Objects::InZoneOf {
                    zone: Zone::Graveyard,
                    players: Players::You,
                    filter: Filter::Any,
                },
                filter,
            )) = *objects
            else {
                return None;
            };
            let eligible = |card: &CardDef| matches(filter, card, P0, Zone::Graveyard);
            if !graveyard
                .iter()
                .filter_map(|name| CARDS.get(name))
                .any(eligible)
            {
                let card = props::ALL
                    .iter()
                    .filter_map(|prop| CARDS.get(prop.card))
                    .find(|card| card.name != def.name && eligible(card))?;
                graveyard.push(card.name);
            }
        }
        if graveyard.len() == setup.graveyard.len() {
            return None;
        }
        setup.graveyard = Vec::leak(graveyard);
        Some(())
    }
}
