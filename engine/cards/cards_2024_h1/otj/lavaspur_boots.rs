// Generated from the card store by `just card header`: notes go below the end marker.
//! Lavaspur Boots {1}
//! Artifact — Equipment
//!
//! Equipped creature gets +1/+0 and has haste and ward {1}. (Whenever it becomes the target of a
//! spell or ability an opponent controls, counter it unless that player pays {1}.)
//! Equip {1}
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::LavaspurBoots
    .abilities(&[
        Ability::static_ability(&LayerSpec {
            affected: Objects::AttachedTo,
            condition: None,
            modifications: &[
                Modification::ModifyPt(1, 0),
                Modification::AddKeywords(Keywords::HASTE),
                Modification::grant(0),
            ],
        }),
        Ability::equip(mana("{1}")),
    ])
    .grants(&[Ability::ward(Cost::mana(mana("{1}")))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const BOOTS: &str = Card::LavaspurBoots;

    /// The opponent's turn, with the Boots on a creature they can target.
    const fn facing(name: &'static str, lands: &'static [&'static str]) -> Scenario {
        Scenario::new(name)
            .battlefield(
                P0,
                &[
                    BOOTS,
                    Prop::Vanilla,
                    Prop::GreenCreature,
                    Card::Mountain,
                    Card::Mountain,
                ],
            )
            .battlefield(P1, lands)
    }

    /// The opponent's turn, with the Boots and two creatures on the table of the seat that
    /// equips them, and the other seat holding removal.
    const fn theirs(name: &'static str) -> Scenario {
        Scenario::new(name)
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(
                P1,
                &[
                    BOOTS,
                    Prop::Vanilla,
                    Prop::GreenCreature,
                    Card::Mountain,
                    Card::Mountain,
                ],
            )
            .battlefield(P0, &[Card::Island; 4])
            .hand(P0, &[Prop::Removal])
    }

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Lavaspur Boots give +1/+0 and haste")
            .battlefield(P0, &[BOOTS, Prop::Vanilla, Card::Mountain, Card::Mountain])
            .actions(&[ME.activates(BOOTS, 1), Resolve, ME.pt(Prop::Vanilla, 3, 1)]),
        theirs("Paying {1} for Lavaspur Boots' ward lets the removal resolve").actions(&[
            THEM.activates(BOOTS, 1),
            THEM.targets(Prop::Vanilla),
            Resolve,
            THEM.passes(),
            ME.casts(Prop::Removal),
            ME.targets(Prop::Vanilla),
            stack(2),
            Resolve,
            ME.yes(),
            stack(1),
            Resolve,
            THEM.has(Zone::Hand, Prop::Vanilla, 1),
        ]),
        theirs("Declining to pay {1} for Lavaspur Boots' ward counters the removal").actions(&[
            THEM.activates(BOOTS, 1),
            THEM.targets(Prop::Vanilla),
            Resolve,
            THEM.passes(),
            ME.casts(Prop::Removal),
            ME.targets(Prop::Vanilla),
            stack(2),
            Resolve,
            ME.no(),
            stack(0),
            THEM.controls(Prop::Vanilla, 1),
        ]),
        // The Boots moved away before the removal is cast, so the first creature has no ward.
        theirs("A creature the Boots left has no ward").actions(&[
            THEM.activates(BOOTS, 1),
            THEM.targets(Prop::Vanilla),
            Resolve,
            THEM.activates(BOOTS, 1),
            THEM.targets(Prop::GreenCreature),
            Resolve,
            THEM.passes(),
            ME.casts(Prop::Removal),
            ME.targets(Prop::Vanilla),
            THEM.has(Zone::Hand, Prop::Vanilla, 1),
        ]),
        facing(
            "An opponent's planeswalker ability aimed at the equipped creature is countered",
            &[Prop::Planeswalker, Card::Island],
        )
        .actions(&[
            ME.activates(BOOTS, 1),
            ME.targets(Prop::Vanilla),
            Resolve,
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.done_attacking(),
            advance_to(2, TurnStep::PrecombatMain),
            THEM.activates(Prop::Planeswalker, 2),
            THEM.targets(Prop::Vanilla),
            stack(2),
            Resolve,
            THEM.no(),
            stack(0),
            ME.controls(Prop::Vanilla, 1),
        ]),
    ];
}
