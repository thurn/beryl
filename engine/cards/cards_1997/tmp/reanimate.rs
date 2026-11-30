// Generated from the card store by `just card header`: notes go below the end marker.
//! Reanimate {B}
//! Sorcery
//!
//! Put target creature card from a graveyard onto the battlefield under your control. You lose life
//! equal to that card's mana value.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Reanimate
    .abilities(&[Ability::spell()
        .target(&TargetSpec::graveyard_card(creature()))
        .effect(&sequence(&[
            put_onto_battlefield(&onto_battlefield_under(target(), you())),
            Effect::LoseLife {
                player: you(),
                amount: Amount::ManaValue(target()),
            },
        ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const REANIMATE: &str = Card::Reanimate;
    const MIMIC: &str = Card::GlasspoolMimic;

    const BOTH_GRAVEYARDS: Scenario = Scenario::setup()
        .hand(P0, &[REANIMATE])
        .battlefield(P0, &[Card::Swamp])
        .graveyard(P0, &[Prop::Flier])
        .graveyard(P1, &[Prop::Vanilla]);

    pub const SCENARIOS: &[Scenario] = &[
        BOTH_GRAVEYARDS
            .titled("Reanimate targets a creature in your graveyard")
            .actions(&[
                ME.casts(REANIMATE),
                ME.targets(Prop::Flier),
                Resolve,
                ME.controls(Prop::Flier, 1),
                THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
                ME.life(17),
            ]),
        BOTH_GRAVEYARDS
            .titled("Reanimate targets a creature in the opponent's graveyard")
            .actions(&[
                ME.casts(REANIMATE),
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.controls(Prop::Vanilla, 1),
                ME.has(Zone::Graveyard, Prop::Flier, 1),
                ME.life(18),
            ]),
        // The Mimic has mana value 3 in the graveyard and 2 once it enters as a copy.
        Scenario::new("Reanimate uses the card's mana value in the graveyard before it copies")
            .interaction(&[MIMIC])
            .hand(P0, &[REANIMATE])
            .battlefield(P0, &[Card::Swamp, Prop::Vanilla])
            .graveyard(P0, &[MIMIC])
            .actions(&[
                ME.casts(REANIMATE),
                Resolve,
                ME.picks_up_to(Prop::Vanilla),
                ME.controls(Prop::Vanilla, 2),
                ME.life(17),
            ]),
    ];
}
