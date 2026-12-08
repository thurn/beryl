// Generated from the card store by `just card header`: notes go below the end marker.
//! Vibrance {3}{R/G}{R/G}
//! Creature — Elemental Incarnation, 4/4
//!
//! When this creature enters, if {R}{R} was spent to cast it, this creature deals 3 damage to any
//! target.
//! When this creature enters, if {G}{G} was spent to cast it, search your library for a land card,
//! reveal it, put it into your hand, then shuffle. You gain 2 life.
//! Evoke {R/G}{R/G}
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Vibrance
    .abilities(&[
        when_enters(&deal_damage_to_any_target(3))
            .only_if(&Condition::SpentMana(mana("{R}{R}")))
            .target(&TargetSpec::any_target()),
        when_enters(&sequence(&[
            search(you(), land(), Found::RevealToHand),
            gain_life(you(), 2),
        ]))
        .only_if(&Condition::SpentMana(mana("{G}{G}"))),
        Ability::evoke(),
    ])
    .casting(&[CastingOption::Evoke {
        cost: mana("{R/G}{R/G}"),
        parts: &[],
    }])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const VIBRANCE: &str = Card::Vibrance;
    const EVOKE: Action = Action::Cast {
        player: P0,
        card: VIBRANCE,
        face: FaceIx::FRONT,
        costs: Castings::only(0),
    };

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Four mana with Helm of Awakening gives Vibrance both enters triggers")
            .interaction(&[Card::HelmOfAwakening])
            .battlefield(
                P0,
                &[
                    Card::HelmOfAwakening,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Forest,
                    Card::Forest,
                ],
            )
            .hand(P0, &[VIBRANCE])
            .library(P0, &[Card::Plains, Prop::Vanilla])
            .actions(&[
                ME.casts(VIBRANCE),
                ME.tapped(Card::Mountain, 2),
                ME.tapped(Card::Forest, 2),
                Resolve,
                ME.answers(
                    DecisionKind::TriggerOrder,
                    Pick::Trigger {
                        card: VIBRANCE,
                        ability: 0,
                    },
                ),
                ME.targets_player(THEM),
                Resolve,
                ME.picks_up_to(Card::Plains),
                Resolve,
                ME.has(Zone::Hand, Card::Plains, 1),
                ME.life(22),
                THEM.life(17),
                Action::assert(Assertion::ManaValue {
                    object: SnapshotRef {
                        zone: Zone::Battlefield,
                        player: P0,
                        name: Some(VIBRANCE),
                        index: 0,
                    },
                    value: 5,
                }),
            ]),
        Scenario::new("Three red mana give Vibrance one three-damage trigger")
            .battlefield(
                P0,
                &[
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Island,
                    Card::Island,
                ],
            )
            .hand(P0, &[VIBRANCE, Card::Forest])
            .battlefield(P1, &[Card::Swamp; 3])
            .hand(P1, &[Prop::FlashCreature])
            .actions(&[
                ME.casts(VIBRANCE),
                Resolve,
                ME.targets_player(THEM),
                Resolve,
                stack(0),
                ME.life(20),
                THEM.life(17),
                ME.passes(),
                THEM.casts(Prop::FlashCreature),
                THEM.controls(Prop::FlashCreature, 1),
                ME.deciding(DecisionKind::Priority, 2),
                THEM.life(17),
            ]),
        Scenario::new("Double Major's copy of an evoked Vibrance cannot search or gain life")
            .interaction(&[Card::DoubleMajor])
            .battlefield(
                P0,
                &[Card::Forest, Card::Forest, Card::Forest, Card::Island],
            )
            .hand(P0, &[VIBRANCE, Card::DoubleMajor])
            .library(P0, &[Card::Plains, Prop::Vanilla])
            .actions(&[
                EVOKE,
                ME.casts(Card::DoubleMajor),
                Resolve,
                Resolve,
                // The copy keeps the choice to use evoke, so its sacrifice triggers.
                stack(2),
                ME.token_pt(VIBRANCE, 4, 4),
                Resolve,
                stack(1),
                ME.life(20),
                ME.has(Zone::Hand, Card::Plains, 0),
                Resolve,
                ME.answers(
                    DecisionKind::TriggerOrder,
                    Pick::Trigger {
                        card: VIBRANCE,
                        ability: 2,
                    },
                ),
                Resolve,
                ME.picks_up_to(Card::Plains),
                Resolve,
                ME.life(22),
                ME.has(Zone::Graveyard, VIBRANCE, 1),
                ME.controls(VIBRANCE, 0),
            ]),
        Scenario::new("Vibrance can search and gain life before evoke sacrifices it")
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Forest,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                ],
            )
            .hand(P0, &[VIBRANCE, Prop::FlashCreature])
            .library(P0, &[Card::Plains, Card::Island, Prop::Vanilla])
            .actions(&[
                EVOKE,
                Resolve,
                ME.answers(
                    DecisionKind::TriggerOrder,
                    Pick::Trigger {
                        card: VIBRANCE,
                        ability: 2,
                    },
                ),
                Resolve,
                ME.deciding(DecisionKind::ChooseUpTo, 3),
                ME.picks_up_to(Card::Plains),
                ME.has(Zone::Hand, Card::Plains, 1),
                ME.life(22),
                ME.controls(VIBRANCE, 1),
                ME.casts(Prop::FlashCreature),
                Resolve,
                ME.controls(Prop::FlashCreature, 1),
                ME.controls(VIBRANCE, 1),
                Resolve,
                ME.has(Zone::Graveyard, VIBRANCE, 1),
            ]),
    ];
}
