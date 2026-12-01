// Generated from the card store by `just card header`: notes go below the end marker.
//! Lightning Greaves {2}
//! Artifact — Equipment
//!
//! Equipped creature has haste and shroud. (It can't be the target of spells or abilities.)
//! Equip {0}
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::LightningGreaves
    .abilities(&[
        Ability::static_ability(&LayerSpec {
            affected: Objects::AttachedTo,
            condition: None,
            modifications: &[Modification::AddKeywords(
                Keywords::HASTE.union(Keywords::SHROUD),
            )],
        }),
        Ability::equip(mana("{0}")),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] =
        &[
            Scenario::new("Lightning Greaves moves between creatures before its host dies")
                .battlefield(
                    P0,
                    &[Card::LightningGreaves, Prop::Vanilla, Prop::GreenCreature],
                )
                .battlefield(P1, &[Prop::Flier])
                .actions(&[
                    ME.activates(Card::LightningGreaves, 1),
                    ME.targets(Prop::Vanilla),
                    Resolve,
                    ME.activates(Card::LightningGreaves, 1),
                    Resolve,
                    ME.passes(),
                    ME.attacks_with(Prop::GreenCreature),
                    ME.done_attacking(),
                    THEM.chooses(DecisionKind::Blocker, Prop::Flier),
                    advance_to(1, TurnStep::PostcombatMain),
                    ME.has(Zone::Graveyard, Prop::GreenCreature, 1),
                    ME.controls(Card::LightningGreaves, 1),
                ]),
            Scenario::new("Lightning Greaves prevents Oust and another Equipment from targeting the equipped creature")
                .interaction(&[Card::Skullclamp])
                .at(1, P0, TurnStep::PostcombatMain)
                .battlefield(
                    P0,
                    &[
                        Card::LightningGreaves,
                        Card::Skullclamp,
                        Prop::Vanilla,
                        Prop::GreenCreature,
                        Prop::Flier,
                        Card::Island,
                    ],
                )
                .battlefield(P1, &[Card::Plains])
                .hand(P1, &[Card::Oust])
                .actions(&[
                    ME.activates(Card::LightningGreaves, 1),
                    ME.targets(Prop::Vanilla),
                    Resolve,
                    ME.activates(Card::Skullclamp, 2),
                    ME.deciding(DecisionKind::Target, 2),
                    ME.targets(Prop::GreenCreature),
                    Resolve,
                    advance_to(2, TurnStep::PrecombatMain),
                    THEM.casts(Card::Oust),
                    THEM.deciding(DecisionKind::Target, 2),
                    THEM.targets(Prop::GreenCreature),
                    Resolve,
                    ME.life(23),
                ]),
        ];
}
