// Generated from the card store by `just card header`: notes go below the end marker.
//! The Tabernacle at Pendrell Vale
//! Legendary Land
//!
//! All creatures have "At the beginning of your upkeep, destroy this creature unless you pay {1}."
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef =
    Printed::TheTabernacleAtPendrellVale
        .abilities(&[Ability::static_ability(&LayerSpec {
            affected: permanents(Filter::Types(Types::CREATURE)),
            condition: None,
            modifications: &[Modification::grant(0)],
        })])
        .grants(&[
            Ability::triggered(&Trigger::step(TurnStep::Upkeep, Players::You))
                .effect(&unless_pays(&destroy(this()), you(), ManaCost::generic(1))),
        ])
        .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const VALE: &str = Card::TheTabernacleAtPendrellVale;
    const CREATURE: &str = Prop::Vanilla;
    const ISLAND: &str = Card::Island;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("declining the payment destroys the creature but not the lands")
            .at(2, P1, TurnStep::End)
            .battlefield(P0, &[VALE, CREATURE, ISLAND])
            .battlefield(P1, &[CREATURE])
            .actions(&[
                advance_to(3, TurnStep::Upkeep),
                Resolve,
                ME.no(),
                ME.has(Zone::Graveyard, CREATURE, 1),
                ME.controls(VALE, 1),
                ME.controls(ISLAND, 1),
                THEM.controls(CREATURE, 1),
            ]),
        Scenario::new("paying {1} keeps the creature")
            .at(2, P1, TurnStep::End)
            .battlefield(P0, &[VALE, CREATURE, ISLAND])
            .actions(&[
                advance_to(3, TurnStep::Upkeep),
                Resolve,
                ME.yes(),
                ME.controls(CREATURE, 1),
                ME.tapped(ISLAND, 1),
            ]),
        Scenario::new("an opponent's creature is checked at its controller's upkeep")
            .at(1, P0, TurnStep::End)
            .battlefield(P0, &[VALE])
            .battlefield(P1, &[CREATURE])
            .actions(&[
                advance_to(2, TurnStep::Upkeep),
                Resolve,
                THEM.has(Zone::Graveyard, CREATURE, 1),
            ]),
        Scenario::new("three different creatures: paying for two destroys the third")
            .interaction(&[Card::HillGiant])
            .at(2, P1, TurnStep::End)
            .battlefield(
                P0,
                &[
                    VALE,
                    CREATURE,
                    Card::HillGiant,
                    Card::GrizzlyBears,
                    Card::Island,
                    Card::Island,
                ],
            )
            .actions(&[
                ME.chooses(DecisionKind::TriggerOrder, CREATURE),
                ME.chooses(DecisionKind::TriggerOrder, Card::HillGiant),
                Resolve,
                ME.yes(),
                Resolve,
                ME.yes(),
                // Only two lands, so the third creature's payment is not offered.
                Resolve,
                // The first trigger chosen goes on the stack first, so it resolves last.
                ME.controls(CREATURE, 0),
                ME.controls(Card::HillGiant, 1),
                ME.controls(Card::GrizzlyBears, 1),
            ]),
        Scenario::new("six creatures each ask for a payment, in an order the controller picks")
            .interaction(&[Card::HillGiant])
            .at(2, P1, TurnStep::End)
            .battlefield(
                P0,
                &[
                    VALE,
                    CREATURE,
                    CREATURE,
                    CREATURE,
                    Card::HillGiant,
                    Card::HillGiant,
                    Card::GrizzlyBears,
                    Card::Island,
                    Card::Island,
                ],
            )
            .actions(&[
                ME.chooses(DecisionKind::TriggerOrder, CREATURE),
                ME.chooses(DecisionKind::TriggerOrder, CREATURE),
                ME.chooses(DecisionKind::TriggerOrder, CREATURE),
                ME.chooses(DecisionKind::TriggerOrder, Card::HillGiant),
                ME.chooses(DecisionKind::TriggerOrder, Card::HillGiant),
                Resolve,
                ME.yes(),
                Resolve,
                ME.yes(),
                // Only two lands, so the other four payments are not offered.
                Resolve,
                Resolve,
                Resolve,
                Resolve,
                // The first chosen resolve last, with no mana left to pay for them.
                ME.controls(CREATURE, 0),
                ME.controls(Card::HillGiant, 1),
                ME.controls(Card::GrizzlyBears, 1),
            ]),
        Scenario::new("a regeneration shield saves the creature from the destruction")
            .at(2, P1, TurnStep::End)
            .battlefield(P0, &[VALE, CREATURE, Card::Plains])
            .hand(P0, &[Prop::Regeneration])
            .actions(&[
                advance_to(3, TurnStep::Upkeep),
                stack(1),
                ME.casts(Prop::Regeneration),
                Resolve,
                Resolve,
                ME.controls(CREATURE, 1),
            ]),
        // Blood Moon makes the Tabernacle a Mountain with no abilities, so no creature is
        // given the upkeep trigger.
        Scenario::new("under Blood Moon the Tabernacle is a Mountain and gives no ability")
            .interaction(&[Card::BloodMoon])
            .at(2, P1, TurnStep::End)
            .battlefield(P0, &[VALE, Card::BloodMoon, CREATURE, ISLAND])
            .actions(&[
                ME.has_subtype(VALE, Subtype::Mountain, true),
                advance_to(3, TurnStep::Upkeep),
                stack(0),
                ME.controls(CREATURE, 1),
            ]),
        // The triggers already on the stack are independent of the land that gave the
        // ability, so they resolve after the Tabernacle is destroyed.
        Scenario::new("a destroyed Tabernacle's triggers still resolve")
            .interaction(&[Card::StripMine])
            .at(2, P1, TurnStep::End)
            .battlefield(P0, &[VALE, CREATURE, ISLAND])
            .battlefield(P1, &[Card::StripMine])
            .actions(&[
                advance_to(3, TurnStep::Upkeep),
                stack(1),
                ME.passes(),
                THEM.activates(Card::StripMine, 1),
                THEM.targets(VALE),
                Resolve,
                ME.has(Zone::Graveyard, VALE, 1),
                Resolve,
                ME.no(),
                ME.has(Zone::Graveyard, CREATURE, 1),
            ]),
    ];
}
