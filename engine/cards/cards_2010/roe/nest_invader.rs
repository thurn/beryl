// Generated from the card store by `just card header`: notes go below the end marker.
//! Nest Invader {1}{G}
//! Creature — Eldrazi Drone, 2/2
//!
//! When this creature enters, create a 0/1 colorless Eldrazi Spawn creature token. It has
//! "Sacrifice this token: Add {C}."
// End of the generated card header.

use crate::prelude::*;

pub static SPAWN: CardDef = Token::EldraziSpawnToken
    .abilities(&[Ability::mana(
        Cost::of_parts(&[CostPart::SACRIFICE]),
        ManaSet::one(ManaColor::Colorless),
    )])
    .card();

pub static CARD: CardDef = Printed::NestInvader
    .abilities(&[when_enters(&create_tokens(you(), &SPAWN, 1))])
    .card()
    .creating(&[&SPAWN]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const INVADER: &str = Card::NestInvader;
    const SPAWN: &str = "Eldrazi Spawn Token";

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("The Spawn pays for a spell on the turn it enters")
            .battlefield(P0, &[Card::Forest; 2])
            .hand(P0, &[INVADER, Prop::Equipment])
            .actions(&[
                ME.casts(INVADER),
                Resolve,
                Resolve,
                ME.token_pt(SPAWN, 0, 1),
                ME.casts(Prop::Equipment),
                Resolve,
                ME.controls(SPAWN, 0),
                ME.controls(Prop::Equipment, 1),
                ME.mana(ManaColor::Colorless, 0),
            ]),
        Scenario::new("A tapped, summoning-sick Spawn adds colorless mana at priority")
            .permanents(P0, &[Permanent::token(SPAWN).sick().tapped()])
            .hand(P0, &[INVADER, Prop::Equipment])
            .actions(&[
                ME.activates(SPAWN, 0),
                stack(0),
                ME.controls(SPAWN, 0),
                ME.mana(ManaColor::Colorless, 1),
                ME.casts(Prop::Equipment),
                Resolve,
                ME.controls(Prop::Equipment, 1),
            ]),
    ];
}
