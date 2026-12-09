//! The Mobilize keyword and its reminder text.

use super::Ctx;
use crate::ability::{Ability, Behavior};
use crate::characteristics::{Colors, Keywords, Subtype, Subtypes, Types};
use crate::effect::{Amount, Effect, Objects, Players};
use crate::ids::TurnStep;
use crate::trigger::{Trigger, TriggerEvent};
use crate::words::SubtypeWords;
use crate::{AbilityIx, CardDef, Face};

/// The short Mobilize label for its attack trigger and the delayed sacrifice it creates.
pub fn mobilize_trigger_label(face: &Face, index: AbilityIx) -> Option<String> {
    let ability = face.abilities.get(index.index())?;
    let trigger = ability.trigger()?;
    let count = if trigger.delayed {
        face.abilities.iter().find_map(|source| {
            let (count, sacrifice, _) = mobilize_parts(source, Some(face))?;
            (sacrifice == index).then_some(count)
        })
    } else {
        mobilize_parts(ability, Some(face)).map(|(count, _, _)| count)
    }?;
    Some(format!("Mobilize {count}"))
}

fn mobilize_parts(
    ability: &Ability,
    face: Option<&Face>,
) -> Option<(u8, AbilityIx, &'static CardDef)> {
    let Behavior::Data(Effect::Sequence(
        [
            Effect::CreateAttackingTokens {
                player: Players::You,
                token,
                count: Amount::Fixed(n),
                attacking: Players::EachOpponent,
            },
            Effect::Delay {
                ability: sacrifice,
                carrying: None,
                object: Some(Objects::Those),
            },
        ],
    )) = ability.body()
    else {
        return None;
    };
    let warrior = token.faces.first()?;
    if !ability.trigger()?.is_this(TriggerEvent::Attacks)
        || ability.condition().is_some()
        || warrior.defined_colors() != Colors::RED
        || warrior.types != Types::CREATURE
        || warrior.subtypes != SubtypeWords::new(Subtypes::of(&[Subtype::Warrior]))
        || (warrior.power, warrior.toughness) != (Some(1), Some(1))
        || warrior.keywords != Keywords::NONE
        || !warrior.abilities.is_empty()
    {
        return None;
    }
    if let Some(face) = face {
        let delayed = face.abilities.get(sacrifice.index())?;
        if !matches!(
            delayed.trigger(),
            Some(Trigger {
                event: TriggerEvent::Step(TurnStep::End),
                whose: Players::EachPlayer,
                delayed: true,
                next_turn: false,
                ..
            })
        ) || !matches!(
            delayed.body(),
            Behavior::Data(Effect::Sacrifice(Objects::CarriedYouControl))
        ) {
            return None;
        }
    }
    Some((*n, *sacrifice, token))
}

impl Ctx {
    pub(super) fn mobilize(&mut self, ability: &Ability, reminder: bool) -> Option<String> {
        let (n, _, token) = mobilize_parts(ability, self.face)?;
        if !reminder {
            return Some(format!("Mobilize {n}"));
        }
        let warriors =
            self.tokens_with_adjectives(token, Amount::Fixed(n), "tapped and attacking ");
        let object = if n == 1 { "it" } else { "them" };
        Some(format!(
            "Mobilize {n} (Whenever this creature attacks, create {warriors}. \
             Sacrifice {object} at the beginning of the next end step.)"
        ))
    }
}
