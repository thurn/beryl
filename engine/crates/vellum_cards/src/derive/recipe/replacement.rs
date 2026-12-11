//! The recipes that make a replacement ability's event happen.

use vellum_card::{Filter, Replaced};
use vellum_engine::Zone;
use vellum_scenario::{P0, P1};

use super::{Recipe, players};

/// Exhaustive for the same reason as `trigger`. There is no event for `Replaced::None`.
pub(super) fn replacement(event: Replaced) -> Vec<Recipe> {
    match event {
        // No card replaces its own discard until madness is built.
        Replaced::None | Replaced::Discarded => vec![],
        Replaced::BeginTurn => vec![Recipe::BeginTurnWithTappedSource],
        Replaced::ThisEnters => vec![Recipe::PlaySource],
        Replaced::Draw(whose, _) | Replaced::DrawOfAny(whose) => {
            players(whose).iter().copied().map(Recipe::Draw).collect()
        }
        Replaced::PutInto(filter, zone) => match zone {
            Zone::Graveyard => vec![
                Recipe::Destroy(P0),
                Recipe::Discard(P0, *filter),
                Recipe::Discard(P1, *filter),
            ],
            Zone::Library => vec![Recipe::GainLife(P0), Recipe::GainLife(P1)],
            Zone::Hand => vec![Recipe::RemoveSource, Recipe::Draw(P0)],
            Zone::Battlefield => vec![Recipe::Cast(P0, *filter, zone, 1), Recipe::ReturnCreature],
            Zone::Exile => vec![Recipe::ExileCreature],
            Zone::Stack => vec![Recipe::Cast(P0, *filter, zone, 1)],
            Zone::Nowhere | Zone::Merged | Zone::Command => vec![],
        },
        // The source itself put into a graveyard: removed from the battlefield, or discarded.
        Replaced::ThisPutInto(Zone::Graveyard) => vec![
            Recipe::RemoveSource,
            Recipe::Destroy(P0),
            Recipe::Discard(P0, Filter::Any),
        ],
        Replaced::ThisPutInto(_) => vec![Recipe::RemoveSource],
        Replaced::Enters { not_cast: true, .. } => vec![Recipe::ReturnCreature],
        Replaced::Enters {
            objects,
            not_cast: false,
        } => vec![
            Recipe::Cast(P0, *objects, Zone::Battlefield, 1),
            Recipe::PlayLand(P0, *objects),
            Recipe::ReturnCreature,
        ],
        Replaced::Damage => vec![
            Recipe::DamagePlayer,
            Recipe::DamageCreature,
            Recipe::Attack(P0),
            Recipe::Attack(P1),
        ],
        // Damage to a player: a burn spell, or an attack by either side.
        Replaced::DamageTo(_) => vec![Recipe::DamagePlayer, Recipe::Attack(P0), Recipe::Attack(P1)],
        Replaced::Tokens { .. } => vec![Recipe::CreateTokens(P0), Recipe::CreateTokens(P1)],
        // A planeswalker entering puts its loyalty counters on it by an effect.
        Replaced::Counters { .. } => vec![Recipe::CastPlaneswalker],
    }
}
