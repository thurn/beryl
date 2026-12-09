// Generated from the card store by `just card header`: notes go below the end marker.
//! Glaring Fleshraker {2}{C}
//! Creature — Eldrazi Drone, 2/2
//!
//! Whenever you cast a colorless spell, create a 0/1 colorless Eldrazi Spawn creature token with
//! "Sacrifice this token: Add {C}."
//! Whenever another colorless creature you control enters, this creature deals 1 damage to each
//! opponent.
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::ELDRAZI_SPAWN;

pub static CARD: CardDef = Printed::GlaringFleshraker
    .abilities(&[
        Ability::triggered(&Trigger::casts(Players::You, Filter::Colorless))
            .effect(&create_tokens(you(), &ELDRAZI_SPAWN, 1)),
        Ability::triggered(&Trigger::of(
            TriggerEvent::Enters,
            vellum_card::Subject::Another(Filter::All(&[
                creature(),
                Filter::Colorless,
                Filter::Whose(&Players::You),
            ])),
        ))
        .effect(&deal_damage_to(each_opponent(), 1)),
    ])
    .card()
    .creating(&[&ELDRAZI_SPAWN]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const FLESHRAKER: &str = Card::GlaringFleshraker;
    const SPAWN: &str = "Eldrazi Spawn Token";

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("A colorless spell makes a Spawn that pays for the next spell")
            .battlefield(P0, &[FLESHRAKER, Card::Plains])
            .hand(P0, &[Prop::Equipment, Prop::Equipment])
            .actions(&[
                ME.casts(Prop::Equipment),
                stack(2),
                Resolve,
                ME.token_pt(SPAWN, 0, 1),
                // The Spawn is a colorless creature entering, so the Fleshraker also triggers.
                Resolve,
                Resolve,
                ME.casts(Prop::Equipment),
                ME.controls(SPAWN, 0),
                // Its cast trigger makes another Spawn, which triggers the Fleshraker again.
                Resolve,
                Resolve,
                Resolve,
                ME.controls(Prop::Equipment, 2),
                ME.token_pt(SPAWN, 0, 1),
            ]),
        Scenario::new("A tapped, summoning-sick Spawn adds colorless mana at priority")
            .battlefield(P0, &[FLESHRAKER])
            .permanents(P0, &[Permanent::token(SPAWN).sick().tapped()])
            .hand(P0, &[Prop::Equipment])
            .actions(&[
                ME.activates(SPAWN, 0),
                stack(0),
                ME.controls(SPAWN, 0),
                ME.mana(ManaColor::Colorless, 1),
                ME.casts(Prop::Equipment),
                stack(2),
                Resolve,
                Resolve,
                Resolve,
                ME.controls(Prop::Equipment, 1),
            ]),
        Scenario::new("Another colorless creature entering deals 1 damage to each opponent")
            .battlefield(P0, &[FLESHRAKER, Card::Plains, Card::Plains, Card::Plains])
            .hand(P0, &[Prop::ColorlessCreature, Prop::Flier])
            .actions(&[
                ME.casts(Prop::ColorlessCreature),
                stack(2),
                // The Spawn the cast trigger makes is itself a colorless creature entering.
                Resolve,
                THEM.life(20),
                stack(2),
                Resolve,
                THEM.life(19),
                Resolve,
                stack(1),
                Resolve,
                THEM.life(18),
                ME.casts(Prop::Flier),
                Resolve,
                THEM.life(18),
            ]),
        // The One Ring is a colorless spell, so casting it makes a Spawn, and the Spawn is another
        // colorless creature entering, which deals 1 damage. The cast trigger resolves above the
        // Ring and the Ring's own enters trigger follows.
        Scenario::new("Casting The One Ring makes a Spawn whose entering deals 1 damage")
            .interaction(&[Card::TheOneRing])
            .battlefield(
                P0,
                &[
                    FLESHRAKER,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                ],
            )
            .hand(P0, &[Card::TheOneRing])
            .actions(&[
                ME.casts(Card::TheOneRing),
                stack(2),
                Resolve,
                ME.token_pt(SPAWN, 0, 1),
                stack(2),
                THEM.life(20),
                Resolve,
                THEM.life(19),
                Resolve,
                ME.controls(Card::TheOneRing, 1),
                THEM.life(19),
            ]),
        // The cast trigger is above the spell on the stack, so it resolves first and does not
        // need the spell to still be there: the Spawn is made though the spell is countered.
        Scenario::new("The Spawn is made though the colorless spell is countered")
            .battlefield(P0, &[FLESHRAKER, Card::Plains])
            .hand(P0, &[Prop::Equipment])
            .battlefield(P1, &[Card::Island, Card::Island])
            .hand(P1, &[Prop::Instant])
            .actions(&[
                ME.casts(Prop::Equipment),
                THEM.casts(Prop::Instant),
                stack(0),
                ME.has(Zone::Graveyard, Prop::Equipment, 1),
                ME.token_pt(SPAWN, 0, 1),
                THEM.life(19),
            ]),
    ];
}
