// Generated from the card store by `just card header`: notes go below the end marker.
//! Wasteland
//! Land
//!
//! {T}: Add {C}.
//! {T}, Sacrifice this land: Destroy target nonbasic land.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Wasteland
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::Colorless)),
        Ability::activated(tap_and_sacrifice())
            .target(&TargetSpec::permanent(nonbasic_land()))
            .effect(&destroy(target())),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Wasteland sacrifices itself to destroy a nonbasic land")
            .battlefield(P0, &[Card::Wasteland])
            .battlefield(P1, &[Prop::NonbasicLand])
            .actions(&[
                ME.activates(Card::Wasteland, 1),
                ME.targets(Prop::NonbasicLand),
                Resolve,
                ME.has(Zone::Graveyard, Card::Wasteland, 1),
                THEM.has(Zone::Graveyard, Prop::NonbasicLand, 1),
            ]),
        Scenario::new("a tapped Wasteland cannot be activated")
            .battlefield(P0, &[Card::Wasteland])
            .battlefield(P1, &[Prop::NonbasicLand])
            .actions(&[
                ME.activates(Card::Wasteland, 0),
                ME.tapped(Card::Wasteland, 1),
                ME.deciding(DecisionKind::Priority, 1),
            ]),
    ];
}
