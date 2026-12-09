//! Neighbouring values of instructions that turn a card or permanent to another face.

use vellum_card::{Effect, Objects, Players};

use super::{Kind, players};

/// A transform becomes a flip and a flip a transform; a meld exiles its source alone, which
/// melds nothing.
pub(super) fn turned(effect: &Effect, add: &mut impl FnMut(Kind, String, Effect)) {
    if let Effect::Transform(o) = *effect {
        add(Kind::EffectObjects, "flip".into(), Effect::Flip(o));
    } else if let Effect::Flip(o) = *effect {
        add(Kind::EffectObjects, "turn".into(), Effect::Transform(o));
    } else if let Effect::Meld(_) = *effect {
        let exile = Effect::Exile(Objects::This);
        add(Kind::EffectObjects, "exile only this".into(), exile);
    }
}

/// Returns the same cards under their owners' control or the control of another player.
pub(super) fn return_under(
    cards: Objects,
    controller: Players,
    add: &mut impl FnMut(Kind, String, Effect),
) {
    add(
        Kind::PutController,
        "under owners".to_owned(),
        Effect::ReturnTransformed { cards, under: None },
    );
    for (name, controller) in players(controller) {
        add(
            Kind::PutController,
            name,
            Effect::ReturnTransformed {
                cards,
                under: Some(controller),
            },
        );
    }
}
