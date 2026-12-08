//! Which instructions Oracle text joins into one sentence: with ", then" or with "and".

use crate::effect::{Effect, Objects, Players};

/// Whether Oracle text joins two instructions with ", then": "draw a card, then discard a
/// card", "shuffles ... into their library, then draws seven cards".
pub(super) fn joined_by_then(before: &Effect, after: &Effect) -> bool {
    if let (Effect::Exile(_), Effect::PutOntoBattlefield(onto)) = (before, after) {
        return onto.objects == Objects::Those;
    }
    matches!(
        (before, after),
        (
            Effect::Draw { .. },
            Effect::Discard { .. } | Effect::PutBack { .. }
        ) | (
            Effect::Discard { .. } | Effect::ShuffleInto { .. } | Effect::PutAnyOnBottom { .. },
            Effect::Draw { .. }
        ) | (
            // "You get X {E}, then you may pay any amount of {E}".
            Effect::AddPlayerCounters { .. },
            Effect::MayPayAnyCounters { .. }
        ) | (
            // "Target player scries X, then draws a card".
            Effect::Scry { .. },
            Effect::Draw { .. }
        ) | (
            Effect::Exile(Objects::InZoneOf { .. }),
            Effect::ShuffleInto { .. }
        ) | (
            // "Choose a card name, then target player mills a card".
            Effect::ChooseValue { .. },
            Effect::Mill { .. } | Effect::Reveal(_)
        ) | (
            // "Create a creature token, then mill a card."
            Effect::CreateTokens {
                player: Players::You,
                ..
            },
            Effect::Mill {
                player: Players::You,
                ..
            }
        ) | (
            // "Exile Jace, then return him to the battlefield transformed".
            Effect::Exile(Objects::This),
            Effect::ReturnTransformed {
                cards: Objects::This | Objects::Those,
                ..
            }
        )
    )
}

/// Whether Oracle text joins two instructions with "and": a player losing life and you
/// gaining it, one player gaining life and getting counters, or creating tokens and exiling cards.
pub(super) fn joined_by_and(before: &Effect, after: &Effect) -> bool {
    if let (
        Effect::GainLife { player: first, .. },
        Effect::AddPlayerCounters { player: second, .. },
    ) = (before, after)
    {
        return first == second;
    }
    matches!(
        (before, after),
        (
            Effect::LoseLife { .. },
            Effect::GainLife {
                player: Players::You,
                ..
            }
        ) | (
            Effect::CreateTokens {
                player: Players::You,
                ..
            },
            Effect::Exile(_)
        ) | (
            Effect::ReturnToHand(Objects::This),
            Effect::Venture {
                player: Players::You
            }
        ) | (
            // "You gain 3 life and draw a card".
            Effect::GainLife {
                player: Players::You,
                ..
            },
            Effect::Draw {
                player: Players::You,
                ..
            }
        )
    )
}
