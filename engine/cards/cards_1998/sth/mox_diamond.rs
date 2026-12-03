// Generated from the card store by `just card header`: notes go below the end marker.
//! Mox Diamond {0}
//! Artifact
//!
//! If this artifact would enter, you may discard a land card instead. If you do, put this artifact
//! onto the battlefield. If you don't, put it into its owner's graveyard.
//! {T}: Add one mana of any color.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::MoxDiamond
    .abilities(&[
        Ability::replacing(&Replacement::enters_unless_you_may(&CostPart::discard(
            land(),
        ))),
        Ability::tap_for_mana(ManaSet::any_color(1)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const MOX: &str = Card::MoxDiamond;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("discarding a land puts Mox Diamond onto the battlefield")
            .hand(P0, &[MOX, Card::Forest])
            .actions(&[
                ME.casts(MOX),
                Resolve,
                ME.yes(),
                ME.controls(MOX, 1),
                ME.has(Zone::Graveyard, Card::Forest, 1),
            ]),
        Scenario::new("declining the discard puts Mox Diamond into the graveyard")
            .hand(P0, &[MOX, Card::Forest])
            .actions(&[
                ME.casts(MOX),
                Resolve,
                ME.no(),
                ME.controls(MOX, 0),
                ME.has(Zone::Graveyard, MOX, 1),
                ME.has(Zone::Hand, Card::Forest, 1),
            ]),
        Scenario::new("with no land card in hand Mox Diamond is put into the graveyard")
            .hand(P0, &[MOX, Prop::Vanilla])
            .actions(&[
                ME.casts(MOX),
                Resolve,
                ME.controls(MOX, 0),
                ME.has(Zone::Graveyard, MOX, 1),
                ME.has(Zone::Hand, Prop::Vanilla, 1),
            ]),
        Scenario::new("Mox Diamond taps for white mana")
            .battlefield(P0, &[MOX])
            .hand(P0, &[Prop::Artifact])
            .actions(&[
                ME.casts(Prop::Artifact),
                Resolve,
                ME.controls(Prop::Artifact, 1),
                ME.tapped(MOX, 1),
            ]),
    ];
}
