//! The Mobilize keyword and its reminder text.

use super::Ctx;
use crate::ability::{Ability, Behavior};
use crate::characteristics::{Colors, Keywords, Subtype, Subtypes, Types};
use crate::effect::{Amount, Effect, Objects, Players};
use crate::ids::TurnStep;
use crate::trigger::{Trigger, TriggerEvent};
use crate::words::SubtypeWords;

impl Ctx {
    pub(super) fn mobilize(&mut self, ability: &Ability, reminder: bool) -> Option<String> {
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
        if let Some(face) = self.face {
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
        if !reminder {
            return Some(format!("Mobilize {n}"));
        }
        let warriors =
            self.tokens_with_adjectives(token, Amount::Fixed(*n), "tapped and attacking ");
        let object = if *n == 1 { "it" } else { "them" };
        Some(format!(
            "Mobilize {n} (Whenever this creature attacks, create {warriors}. \
             Sacrifice {object} at the beginning of the next end step.)"
        ))
    }
}
