// Generated from the card store by `just card header`: notes go below the end marker.
//! Skateboard {1}
//! Artifact — Equipment
//!
//! When this Equipment enters, tap target permanent.
//! Equipped creature gets +1/+0 and has haste.
//! Equip {1} ({1}: Attach to target creature you control. Equip only as a sorcery.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Skateboard
    .abilities(&[
        when_enters(&Effect::Tap(target())).target(&TargetSpec::permanent(Filter::Any)),
        Ability::static_ability(&LayerSpec {
            affected: Objects::AttachedTo,
            condition: None,
            modifications: &[
                Modification::ModifyPt(1, 0),
                Modification::AddKeywords(Keywords::HASTE),
            ],
        }),
        Ability::equip(mana("{1}")),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const BOARD: &str = Card::Skateboard;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Skateboard taps a blocker and its new rider attacks immediately")
            .battlefield(P0, &[Card::Island; 4])
            .battlefield(P1, &[Prop::Flier])
            .hand(P0, &[BOARD, Prop::Vanilla])
            .actions(&[
                ME.casts(Prop::Vanilla),
                Resolve,
                ME.casts(BOARD),
                Resolve,
                ME.targets(Prop::Flier),
                Resolve,
                THEM.tapped(Prop::Flier, 1),
                ME.activates(BOARD, 2),
                Resolve,
                ME.pt(Prop::Vanilla, 3, 1),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(17),
            ]),
        Scenario::new("Moving Skateboard removes the power bonus from its old rider")
            .battlefield(
                P0,
                &[
                    BOARD,
                    Prop::Vanilla,
                    Prop::GreenCreature,
                    Card::Island,
                    Card::Forest,
                ],
            )
            .actions(&[
                ME.activates(BOARD, 2),
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.pt(Prop::Vanilla, 3, 1),
                ME.pt(Prop::GreenCreature, 2, 2),
                ME.activates(BOARD, 2),
                ME.targets(Prop::GreenCreature),
                Resolve,
                ME.pt(Prop::Vanilla, 2, 1),
                ME.pt(Prop::GreenCreature, 3, 2),
            ]),
        Scenario::new("Skateboard can tap an opposing land")
            .battlefield(P0, &[Card::Island])
            .battlefield(P1, &[Card::Plains])
            .hand(P0, &[BOARD])
            .actions(&[
                ME.casts(BOARD),
                Resolve,
                ME.targets(Card::Plains),
                Resolve,
                THEM.tapped(Card::Plains, 1),
            ]),
    ];
}
