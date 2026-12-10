//! Scenario recipes and setups that satisfy graveyard conditions.

use vellum_card::{
    Amount, CardDef, Castings, Comparison, Condition, FaceIx, Filter, Modification, Objects,
    Players, Subject, Trigger, Types,
};
use vellum_engine::Zone;
use vellum_scenario::{Action, P0, P1};

use super::{Recipe, on};
use super::opening::{Opening, matches};
use crate::derive::play::Stimulus;
use crate::{CARDS, names, props};

/// The recipes of a static ability's parts that give cards in a graveyard a way to be cast
/// from there: escape and retrace.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other modification grants no way to cast"
)]
pub(super) fn graveyard_grants(modifications: &[Modification]) -> impl Iterator<Item = Recipe> {
    modifications
        .iter()
        .filter_map(|modification| match modification {
            Modification::GrantEscape => Some(Recipe::Escape),
            Modification::GrantRetrace => Some(Recipe::Retrace),
            _ => None,
        })
}

pub(super) fn graveyard_recipe(condition: &Condition) -> Option<Recipe> {
    match condition {
        Condition::Compare(
            Amount::CardTypesAmong(Objects::InZoneOf {
                zone: Zone::Graveyard,
                players: Players::You,
                filter: Filter::Any,
            }),
            Comparison::AtLeast,
            Amount::Fixed(count),
        ) => Some(Recipe::WithGraveyardTypes(*count)),
        Condition::Compare(
            Amount::Count(Objects::InZoneOf {
                zone: Zone::Graveyard,
                players: Players::You,
                filter,
            }),
            Comparison::AtLeast,
            Amount::Fixed(count),
        ) => Some(Recipe::WithGraveyardCards(*filter, *count)),
        _ => None,
    }
}

impl Opening {
    /// P0 casts a sorcery from their graveyard with the escape the source grants, exiling
    /// three other cards there.
    pub(super) fn granted_escape(mut self) -> Self {
        let card = props::SORCERY.card;
        self.start.setup.players[P0.index()].hand = &[names::PLAINS];
        self.start.setup.players[P0.index()].graveyard =
            Vec::leak(vec![card, names::PLAINS, names::ISLAND, names::MOUNTAIN]);
        self.stimuli.push(Stimulus::Try(Action::Cast {
            player: P0,
            card,
            face: FaceIx::FRONT,
            costs: Castings::ESCAPE,
        }));
        self
    }

    /// P0 casts a creature card from their graveyard with the retrace the source grants,
    /// discarding the land card in their hand.
    pub(super) fn granted_retrace(mut self) -> Self {
        let card = props::VANILLA.card;
        self.start.setup.players[P0.index()].hand = &[names::ISLAND];
        self.start.setup.players[P0.index()].graveyard = Vec::leak(vec![card]);
        self.stimuli.push(Stimulus::Try(Action::Cast {
            player: P0,
            card,
            face: FaceIx::FRONT,
            costs: Castings::NONE.with_retrace(),
        }));
        self
    }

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

/// A graveyard arrival can follow a permanent dying, a discard, or a batch of cards milled.
pub(super) fn graveyard(event: Trigger, from: Option<Zone>, filter: Filter) -> Vec<Recipe> {
    match from {
        None | Some(Zone::Battlefield) if matches!(event.subject, Subject::This) => {
            vec![Recipe::RemoveSource, Recipe::Destroy(P1)]
        }
        None if event.batched => {
            let mut recipes = on(event, |player| Recipe::Discard(player, filter));
            recipes.extend(on(event, |player| Recipe::MillBatch(player, filter)));
            recipes
        }
        Some(Zone::Library) if event.batched => {
            on(event, |player| Recipe::MillBatch(player, filter))
        }
        None | Some(Zone::Hand) => on(event, |player| Recipe::Discard(player, filter)),
        Some(_) => Vec::new(),
    }
}
