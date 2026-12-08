// Generated from the card store by `just card header`: notes go below the end marker.
//! Swords to Plowshares {W}
//! Instant
//!
//! Exile target creature. Its controller gains life equal to its power.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SwordsToPlowshares
    .abilities(&[Ability::spell()
        .target(&TargetSpec::creature())
        .effect(&sequence(&[
            exile(target()),
            Effect::GainLife {
                player: its_controller(),
                amount: Amount::Power(target()),
            },
        ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SWORDS: &str = Card::SwordsToPlowshares;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new(
            "Swords to Plowshares exiles an opposing creature and gives its controller life",
        )
        .battlefield(P0, &[Card::Plains])
        .battlefield(P1, &[Prop::Vanilla])
        .hand(P0, &[SWORDS])
        .actions(&[
            ME.casts(SWORDS),
            Resolve,
            THEM.has(Zone::Exile, Prop::Vanilla, 1),
            THEM.life(22),
            ME.life(20),
        ]),
        Scenario::new("Swords to Plowshares gives you life for exiling your own creature")
            .battlefield(P0, &[Card::Plains, Prop::Flier])
            .hand(P0, &[SWORDS])
            .actions(&[
                ME.casts(SWORDS),
                Resolve,
                ME.has(Zone::Exile, Prop::Flier, 1),
                ME.life(23),
                THEM.life(20),
            ]),
        Scenario::new("Swords to Plowshares uses the creature's power including Giant Growth")
            .interaction(&[Card::GiantGrowth])
            .battlefield(P0, &[Card::Plains, Card::Forest])
            .battlefield(P1, &[Prop::Vanilla])
            .hand(P0, &[SWORDS, Card::GiantGrowth])
            .actions(&[
                ME.casts(Card::GiantGrowth),
                Resolve,
                THEM.pt(Prop::Vanilla, 5, 4),
                ME.casts(SWORDS),
                Resolve,
                THEM.has(Zone::Exile, Prop::Vanilla, 1),
                THEM.life(25),
                ME.life(20),
            ]),
        Scenario::new("Swords to Plowshares gives zero life for a creature with negative power")
            .interaction(&[Card::Scar])
            .battlefield(P0, &[Card::Plains, Card::Swamp])
            .battlefield(P1, &[Prop::ColorlessCreature])
            .hand(P0, &[SWORDS, Card::Scar])
            .actions(&[
                ME.casts(Card::Scar),
                Resolve,
                THEM.pt(Prop::ColorlessCreature, -1, 1),
                ME.casts(SWORDS),
                Resolve,
                THEM.has(Zone::Exile, Prop::ColorlessCreature, 1),
                THEM.life(20),
                ME.life(20),
            ]),
        Scenario::new("Swords to Plowshares gives life to the controller of a stolen creature")
            .interaction(&[Card::ControlMagic])
            .battlefield(
                P0,
                &[
                    Card::Plains,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .battlefield(P1, &[Prop::Vanilla])
            .hand(P0, &[SWORDS, Card::ControlMagic])
            .actions(&[
                ME.casts(Card::ControlMagic),
                Resolve,
                ME.controls(Prop::Vanilla, 1),
                ME.casts(SWORDS),
                Resolve,
                THEM.has(Zone::Exile, Prop::Vanilla, 1),
                ME.life(22),
                THEM.life(20),
            ]),
        Scenario::new("Swords to Plowshares gives no life if its target leaves before resolution")
            .interaction(&[Card::LightningBolt])
            .battlefield(P0, &[Card::Plains])
            .battlefield(P1, &[Card::Mountain, Prop::Vanilla])
            .hand(P0, &[SWORDS])
            .hand(P1, &[Card::LightningBolt])
            .actions(&[
                ME.casts(SWORDS),
                THEM.casts(Card::LightningBolt),
                THEM.targets(Prop::Vanilla),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
                THEM.has(Zone::Exile, Prop::Vanilla, 0),
                THEM.life(20),
                ME.life(20),
            ]),
    ];
}
