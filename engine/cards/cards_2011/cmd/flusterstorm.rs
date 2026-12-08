// Generated from the card store by `just card header`: notes go below the end marker.
//! Flusterstorm {U}
//! Instant
//!
//! Counter target instant or sorcery spell unless its controller pays {1}.
//! Storm (When you cast this spell, copy it for each spell cast before it this turn. You may choose
//! new targets for the copies.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Flusterstorm
    .abilities(&[
        Ability::spell()
            .target(&TargetSpec::one(TargetKind::Spell, instant_or_sorcery()))
            .effect(&unless_its_controller_pays(
                &counter(target()),
                ManaCost::generic(1),
            )),
        Ability::storm(),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new(
            "Flusterstorm's original taxes a sorcery after the storm trigger is countered",
        )
        .interaction(&[Card::Stifle])
        .at(2, P1, TurnStep::PrecombatMain)
        .battlefield(P0, &[Card::Island, Prop::Vanilla])
        .hand(P0, &[Card::Flusterstorm])
        .battlefield(P1, &[Card::Plains, Card::Island])
        .hand(P1, &[Prop::Sorcery, Card::Stifle])
        .actions(&[
            THEM.casts(Prop::Sorcery),
            ME.casts(Card::Flusterstorm),
            THEM.casts(Card::Stifle),
            Resolve,
            stack(2),
            Resolve,
            THEM.has(Zone::Graveyard, Prop::Sorcery, 1),
            ME.controls(Prop::Vanilla, 1),
        ]),
        Scenario::new("Each Flusterstorm copy asks for its own payment")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Island, Prop::Vanilla])
            .hand(P0, &[Card::Flusterstorm])
            .battlefield(P1, &[Card::Plains; 4])
            .hand(P1, &[Prop::Equipment, Prop::Sorcery])
            .actions(&[
                THEM.casts(Prop::Equipment),
                Resolve,
                THEM.casts(Prop::Sorcery),
                ME.casts(Card::Flusterstorm),
                Resolve,
                ME.targets(Prop::Sorcery),
                ME.targets(Prop::Sorcery),
                stack(4),
                Resolve,
                THEM.yes(),
                THEM.tapped(Card::Plains, 3),
                Resolve,
                THEM.no(),
                THEM.has(Zone::Graveyard, Prop::Sorcery, 1),
                ME.controls(Prop::Vanilla, 1),
            ]),
        Scenario::new("Flusterstorm copies can target different spells")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Island, Prop::Vanilla])
            .hand(P0, &[Card::Flusterstorm])
            .battlefield(
                P1,
                &[
                    Card::Plains,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .hand(P1, &[Prop::Sorcery, Prop::Removal])
            .actions(&[
                THEM.casts(Prop::Sorcery),
                THEM.casts(Prop::Removal),
                ME.casts(Card::Flusterstorm),
                ME.targets(Prop::Removal),
                Resolve,
                ME.targets(Prop::Removal),
                ME.targets(Prop::Sorcery),
                stack(5),
                Resolve,
                THEM.no(),
                Resolve,
                THEM.no(),
                THEM.has(Zone::Graveyard, Prop::Sorcery, 1),
                THEM.has(Zone::Graveyard, Prop::Removal, 1),
                ME.controls(Prop::Vanilla, 1),
            ]),
        Scenario::new("Flusterstorm cannot target a creature spell")
            .battlefield(P0, &[Card::Island, Card::Island])
            .hand(P0, &[Card::Flusterstorm, Prop::Instant])
            .battlefield(P1, &[Card::Swamp, Card::Swamp, Card::Swamp])
            .hand(P1, &[Prop::FlashCreature])
            .actions(&[
                THEM.casts(Prop::FlashCreature),
                Action::assert(Assertion::CastAvailable {
                    player: P0,
                    zone: Zone::Hand,
                    card: Card::Flusterstorm,
                    available: false,
                }),
                Resolve,
                THEM.controls(Prop::FlashCreature, 1),
                ME.has(Zone::Hand, Card::Flusterstorm, 1),
            ]),
    ];
}
