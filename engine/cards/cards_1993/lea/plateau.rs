// Generated from the card store by `just card header`: notes go below the end marker.
//! Plateau
//! Land — Mountain Plains
//!
//! ({T}: Add {R} or {W}.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Plateau
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::Red)),
        Ability::tap_for_mana(ManaSet::one(ManaColor::White)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const LAND: &str = Card::Plateau;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Plateau pays for white and red spells")
            .interaction(&[Card::LightningBolt])
            .battlefield(P0, &[LAND, LAND])
            .hand(P0, &[Prop::Artifact, Card::LightningBolt])
            .actions(&[
                ME.has_subtype(LAND, Subtype::Plains, true),
                ME.has_subtype(LAND, Subtype::Mountain, true),
                ME.casts(Prop::Artifact),
                Resolve,
                ME.controls(Prop::Artifact, 1),
                ME.casts(Card::LightningBolt),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(17),
            ]),
        Scenario::new("Wasteland can destroy Plateau")
            .interaction(&[Card::Wasteland])
            .battlefield(P0, &[Card::Wasteland])
            .battlefield(P1, &[LAND, Card::Plains])
            .actions(&[
                ME.activates(Card::Wasteland, 1),
                ME.targets(LAND),
                Resolve,
                THEM.has(Zone::Graveyard, LAND, 1),
                THEM.controls(Card::Plains, 1),
            ]),
        Scenario::new("Blood Moon takes away Plateau's Plains subtype")
            .interaction(&[Card::BloodMoon])
            .battlefield(P0, &[LAND])
            .battlefield(P1, &[Card::BloodMoon])
            .hand(P0, &[Card::Plains, Prop::Artifact])
            .actions(&[
                ME.has_subtype(LAND, Subtype::Plains, false),
                ME.has_subtype(LAND, Subtype::Mountain, true),
                ME.deciding(DecisionKind::Priority, 2),
            ]),
    ];
}
