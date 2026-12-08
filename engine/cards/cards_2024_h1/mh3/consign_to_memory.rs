// Generated from the card store by `just card header`: notes go below the end marker.
//! Consign to Memory {U}
//! Instant
//!
//! Replicate {1} (When you cast this spell, copy it for each time you paid its replicate cost. You
//! may choose new targets for the copies.)
//! Counter target triggered ability or colorless spell.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ConsignToMemory
    .casting(&[CastingOption::Replicate(mana("{1}"))])
    .abilities(&[
        Ability::replicate(),
        Ability::spell()
            .target(&TargetSpec::one(
                TargetKind::SpellOrTriggeredAbility,
                Filter::Colorless,
            ))
            .effect(&counter(target())),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const CONSIGN: &str = Card::ConsignToMemory;

    const fn chalice_response(title: &'static str, islands: &'static [&'static str]) -> Scenario {
        Scenario::new(title)
            .interaction(&[Card::ChaliceOfTheVoid])
            .hand(P0, &[CONSIGN])
            .battlefield(P0, islands)
            .battlefield(P1, &[Card::ChaliceOfTheVoid])
            .at(2, P1, TurnStep::PrecombatMain)
    }

    pub const SCENARIOS: &[Scenario] = &[
        chalice_response("Consign counters a triggered ability", &[Card::Island])
            .hand(P1, &[Prop::ColorlessCreature])
            .actions(&[
                THEM.casts(Prop::ColorlessCreature),
                ME.casts(CONSIGN),
                ME.targets(Card::ChaliceOfTheVoid),
                Resolve,
                THEM.controls(Prop::ColorlessCreature, 1),
            ]),
        Scenario::new("Consign counters a colorless spell")
            .hand(P0, &[CONSIGN])
            .battlefield(P0, &[Card::Island])
            .hand(P1, &[Prop::ColorlessCreature])
            .at(2, P1, TurnStep::PrecombatMain)
            .actions(&[
                THEM.casts(Prop::ColorlessCreature),
                ME.casts(CONSIGN),
                THEM.has(Zone::Graveyard, Prop::ColorlessCreature, 1),
            ]),
        Scenario::new("Consign counters a spell with devoid")
            .interaction(&[Card::SowingMycospawn])
            .hand(P0, &[CONSIGN])
            .battlefield(P0, &[Card::Island])
            .hand(P1, &[Card::SowingMycospawn])
            .battlefield(P1, &[Card::Forest; 4])
            .library(P1, &[Card::Island, Card::Plains])
            .at(2, P1, TurnStep::PrecombatMain)
            .actions(&[
                THEM.casts(Card::SowingMycospawn),
                Resolve,
                THEM.picks_up_to(Card::Plains),
                ME.casts(CONSIGN),
                THEM.has(Zone::Graveyard, Card::SowingMycospawn, 1),
                THEM.controls(Card::Plains, 1),
            ]),
        Scenario::new("Consign cannot target a colored spell")
            .hand(P0, &[CONSIGN, Prop::Instant])
            .battlefield(P0, &[Card::Island; 2])
            .hand(P1, &[Prop::GreenCreature])
            .battlefield(P1, &[Card::Forest; 2])
            .at(2, P1, TurnStep::PrecombatMain)
            .actions(&[
                THEM.casts(Prop::GreenCreature),
                ME.deciding(DecisionKind::Priority, 2),
                ME.casts(Prop::Instant),
                THEM.has(Zone::Graveyard, Prop::GreenCreature, 1),
                ME.has(Zone::Hand, CONSIGN, 1),
            ]),
        chalice_response(
            "One replicate payment lets Consign counter both targets",
            &[Card::Island; 2],
        )
        .hand(P1, &[Prop::ColorlessCreature])
        .actions(&[
            THEM.casts(Prop::ColorlessCreature),
            ME.casts(CONSIGN),
            ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
            ME.targets(Card::ChaliceOfTheVoid),
            Resolve,
            ME.targets(Prop::ColorlessCreature),
            stack(4),
            Resolve,
            Resolve,
            stack(0),
            THEM.has(Zone::Graveyard, Prop::ColorlessCreature, 1),
        ]),
        chalice_response(
            "Two replicate copies resolve after Consign is countered",
            &[Card::Island; 3],
        )
        .interaction(&[Card::ChaliceOfTheVoid, Card::GlaringFleshraker])
        .hand(P1, &[Prop::ColorlessCreature, Prop::Instant])
        .battlefield(
            P1,
            &[
                Card::ChaliceOfTheVoid,
                Card::GlaringFleshraker,
                Card::Island,
                Card::Island,
            ],
        )
        .actions(&[
            THEM.casts(Prop::ColorlessCreature),
            Action::order_trigger(P1, Card::ChaliceOfTheVoid, 1),
            THEM.passes(),
            ME.casts(CONSIGN),
            ME.answers(DecisionKind::Mode, Pick::Number { n: 2 }),
            ME.targets(Card::ChaliceOfTheVoid),
            THEM.casts(Prop::Instant),
            THEM.targets(CONSIGN),
            Resolve,
            ME.has(Zone::Graveyard, CONSIGN, 1),
            Resolve,
            ME.targets(Prop::ColorlessCreature),
            ME.targets(Card::GlaringFleshraker),
            stack(5),
            Resolve,
            Resolve,
            Resolve,
            stack(0),
            THEM.has(Zone::Graveyard, Prop::ColorlessCreature, 1),
            ME.life(20),
        ]),
    ];
}
