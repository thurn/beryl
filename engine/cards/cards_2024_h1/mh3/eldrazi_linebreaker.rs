// Generated from the card store by `just card header`: notes go below the end marker.
//! Eldrazi Linebreaker {1}{C}{R}
//! Creature — Eldrazi, 3/3
//!
//! Devoid (This card has no color.)
//! Trample
//! At the beginning of combat on your turn, target creature you control gains haste and gets +X/+0
//! until end of turn, where X is the number of Eldrazi you control.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::EldraziLinebreaker
    .keywords(Keywords::DEVOID.union(Keywords::TRAMPLE))
    .abilities(&[
        Ability::triggered(&Trigger::step(TurnStep::BeginningOfCombat, Players::You))
            .target(&TargetSpec::permanent(creature_you_control()))
            .effect(&modify(
                target(),
                &[
                    Modification::AddKeywords(Keywords::HASTE),
                    Modification::ModifyPtBy(
                        &Amount::Count(&permanents(Filter::All(&[
                            Filter::Subtype(Subtype::Eldrazi),
                            Filter::Whose(&Players::You),
                        ]))),
                        &Amount::Fixed(0),
                    ),
                ],
                Duration::EndOfTurn,
            )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const LINEBREAKER: &str = Card::EldraziLinebreaker;
    const SPAWN: &str = "Eldrazi Spawn Token";

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Eldrazi Linebreaker can attack on the turn it enters")
            .interaction(&[Card::AncientTomb])
            .battlefield(P0, &[Card::Mountain, Card::AncientTomb])
            .battlefield(P1, &[Prop::Vanilla])
            .hand(P0, &[LINEBREAKER])
            .actions(&[
                ME.casts(LINEBREAKER),
                Resolve,
                ME.colored(Zone::Battlefield, LINEBREAKER, Colors::NONE),
                advance_to(1, TurnStep::BeginningOfCombat),
                Resolve,
                ME.pt(LINEBREAKER, 4, 3),
                ME.passes(),
                ME.attacks_with(LINEBREAKER),
                THEM.chooses(DecisionKind::Blocker, Prop::Vanilla),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(17),
            ]),
        Scenario::new("Eldrazi Linebreaker counts Eldrazi Spawn once at resolution")
            .interaction(&[Card::NestInvader, Card::SpatialContortion])
            .hand(P0, &[Card::NestInvader, Card::SpatialContortion])
            .battlefield(
                P0,
                &[
                    LINEBREAKER,
                    Prop::Vanilla,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                ],
            )
            .battlefield(P1, &[Prop::ColorlessCreature])
            .actions(&[
                ME.casts(Card::NestInvader),
                Resolve,
                Resolve,
                ME.controls(SPAWN, 1),
                ME.passes(),
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.pt(Prop::Vanilla, 5, 1),
                ME.casts(Card::SpatialContortion),
                ME.targets(Prop::ColorlessCreature),
                ME.controls(SPAWN, 0),
                ME.pt(Prop::Vanilla, 5, 1),
                Resolve,
                THEM.has(Zone::Graveyard, Prop::ColorlessCreature, 1),
            ]),
    ];
}
