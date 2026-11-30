// Generated from the card store by `just card header`: notes go below the end marker.
//! Skullclamp {1}
//! Artifact — Equipment
//!
//! Equipped creature gets +1/-1.
//! Whenever equipped creature dies, draw two cards.
//! Equip {1}
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Skullclamp
    .abilities(&[
        Ability::static_ability(&LayerSpec {
            affected: Objects::AttachedTo,
            condition: None,
            modifications: &[Modification::ModifyPt(1, -1)],
        }),
        Ability::triggered(&Trigger::of(
            TriggerEvent::Dies,
            beryl_card::Subject::AttachedTo,
        ))
        .effect(&draw(you(), 2)),
        Ability::equip(mana("{1}")),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Skullclamp kills a 1/1 and draws two cards")
            .interaction(&[Card::SoulWarden])
            .battlefield(P0, &[Card::Skullclamp, Card::SoulWarden, Card::Island])
            .library(P0, &[Card::Plains, Card::Forest, Card::Mountain])
            .library(P1, &[Card::Island, Card::Island])
            .actions(&[
                ME.activates(Card::Skullclamp, 2),
                Resolve,
                ME.has(Zone::Graveyard, Card::SoulWarden, 1),
                Resolve,
                ME.has(Zone::Hand, Card::Plains, 1),
                ME.has(Zone::Hand, Card::Forest, 1),
                ME.has_cards(Zone::Hand, 2),
                THEM.has_cards(Zone::Hand, 0),
            ]),
        Scenario::new("Skullclamp equips a 2/2")
            .battlefield(P0, &[Card::Skullclamp, Prop::GreenCreature, Card::Island])
            .actions(&[
                ME.activates(Card::Skullclamp, 2),
                Resolve,
                ME.pt(Prop::GreenCreature, 3, 1),
            ]),
        Scenario::new("Skullclamp does not trigger when its creature is exiled")
            .interaction(&[Card::Flickerwisp])
            .battlefield(
                P0,
                &[
                    Card::Skullclamp,
                    Prop::GreenCreature,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                ],
            )
            .hand(P0, &[Card::Flickerwisp])
            .library(P0, &[Card::Island, Card::Forest, Card::Mountain])
            .actions(&[
                ME.activates(Card::Skullclamp, 2),
                Resolve,
                ME.casts(Card::Flickerwisp),
                Resolve,
                ME.targets(Prop::GreenCreature),
                Resolve,
                ME.has(Zone::Exile, Prop::GreenCreature, 1),
                ME.has_cards(Zone::Hand, 0),
            ]),
    ];
}
