// Generated from the card store by `just card header`: notes go below the end marker.
//! Redirect {U}{U}
//! Instant
//!
//! You may choose new targets for target spell.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Redirect
    .abilities(&[Ability::spell()
        .target(&TargetSpec::spell())
        .effect(&Effect::OnStack(StackEffect::ChangeTargets {
            of: target(),
            how: TargetChange::ChooseNew,
        }))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const REDIRECT: &str = Card::Redirect;
    const FROST: &str = Card::FrostBreath;

    /// The opponent's Frost Breath on the Elk and the Bear while `ME` holds Redirect, with the
    /// Spirit as another creature a target may change to.
    const fn frost_on_two(name: &'static str) -> Scenario {
        Scenario::new(name)
            .interaction(&[FROST])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(
                P0,
                &[
                    Card::Island,
                    Card::Island,
                    Prop::Vanilla,
                    Prop::GreenCreature,
                ],
            )
            .hand(P0, &[REDIRECT])
            .battlefield(P1, &[Card::Island, Card::Island, Card::Island, Prop::Flier])
            .hand(P1, &[FROST])
    }

    pub const SCENARIOS: &[Scenario] = &[
        // The ruling: a spell with several targets may have some changed and the rest left
        // alone. The Elk's target moves to the Spirit and the Bear's is kept.
        frost_on_two("Redirect changes one target of a spell and keeps the other").actions(&[
            THEM.casts(FROST),
            THEM.target_count(2),
            THEM.targets(Prop::Vanilla),
            THEM.targets(Prop::GreenCreature),
            ME.casts(REDIRECT),
            Resolve,
            ME.targets(Prop::Flier),
            ME.targets(Prop::GreenCreature),
            Resolve,
            THEM.tapped(Prop::Flier, 1),
            ME.tapped(Prop::GreenCreature, 1),
            ME.tapped(Prop::Vanilla, 0),
        ]),
        // "You may": every target can be kept, and the spell resolves as it was cast.
        frost_on_two("Redirect can leave every target as it was").actions(&[
            THEM.casts(FROST),
            THEM.target_count(2),
            THEM.targets(Prop::Vanilla),
            THEM.targets(Prop::GreenCreature),
            ME.casts(REDIRECT),
            Resolve,
            ME.targets(Prop::Vanilla),
            ME.targets(Prop::GreenCreature),
            Resolve,
            THEM.tapped(Prop::Flier, 0),
            ME.tapped(Prop::GreenCreature, 1),
            ME.tapped(Prop::Vanilla, 1),
        ]),
    ];
}
