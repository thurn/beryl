// Generated from the card store by `just card header`: notes go below the end marker.
//! Sneak Attack {3}{R}
//! Enchantment
//!
//! {R}: You may put a creature card from your hand onto the battlefield. That creature gains haste.
//! Sacrifice the creature at the beginning of the next end step.
// End of the generated card header.

use crate::prelude::*;

/// The creature is chosen from the hand only if the player says yes, and the sacrifice is a
/// delayed trigger that carries the creature: it does nothing if the creature has left the
/// battlefield, even if it came back as a new object.
pub static CARD: CardDef = Printed::SneakAttack
    .abilities(&[
        Ability::activated(Cost::mana(mana("{R}"))).effect(&sequence(&[
            may_choose_hidden(
                you(),
                cards_in(Zone::Hand, &you(), Filter::Types(Types::CREATURE)),
                Prompt::new(Purpose::Look)
                    .most(1)
                    .places(Place::Battlefield, Place::None),
            ),
            put_onto_battlefield(&PutOnto {
                objects: those(),
                under: None,
                tapped: false,
                linked: false,
                attacking: None,
                counters: None,
            }),
            // With no creature put onto the battlefield there is nothing to give haste or
            // sacrifice, so no delayed trigger is created.
            if_then(
                Condition::OnBattlefield(those()),
                &sequence(&[
                    modify(
                        those(),
                        &[Modification::AddKeywords(Keywords::HASTE)],
                        Duration::Indefinite,
                    ),
                    delay_with(1, those()),
                ]),
            ),
        ])),
        Ability::triggered(&Trigger::step(TurnStep::End, Players::EachPlayer).next())
            .effect(&sacrifice(carried_objects_you_control())),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SNEAK: &str = Card::SneakAttack;
    const CREATURE: &str = Prop::Vanilla;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Sneak Attack puts a creature onto the battlefield and sacrifices it")
            .battlefield(P0, &[SNEAK, Card::Mountain])
            .hand(P0, &[CREATURE, Prop::Instant])
            .hand(P1, &[Prop::GreenCreature])
            .actions(&[
                ME.activates(SNEAK, 0),
                Resolve,
                ME.picks_up_to(CREATURE),
                ME.controls(CREATURE, 1),
                ME.has(Zone::Hand, Prop::Instant, 1),
                THEM.controls(Prop::GreenCreature, 0),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(CREATURE),
                advance_to(1, TurnStep::End),
                Resolve,
                ME.has(Zone::Graveyard, CREATURE, 1),
                ME.controls(CREATURE, 0),
            ]),
        Scenario::new("Sneak Attack may put no creature onto the battlefield")
            .battlefield(P0, &[SNEAK, Card::Mountain])
            .hand(P0, &[CREATURE])
            .actions(&[
                ME.activates(SNEAK, 0),
                Resolve,
                ME.done_picking(),
                ME.controls(CREATURE, 0),
                ME.has(Zone::Hand, CREATURE, 1),
            ]),
        Scenario::new("Sneak Attack does not sacrifice a creature that left and was cast again")
            .interaction(&[Card::Unsubstantiate])
            .battlefield(P0, &[SNEAK, Card::Mountain, Card::Island, Card::Island])
            .hand(P0, &[CREATURE])
            .battlefield(P1, &[Card::Island; 2])
            .hand(P1, &[Card::Unsubstantiate])
            .actions(&[
                ME.activates(SNEAK, 0),
                Resolve,
                ME.picks_up_to(CREATURE),
                THEM.casts(Card::Unsubstantiate),
                ME.has(Zone::Hand, CREATURE, 1),
                ME.casts(CREATURE),
                Resolve,
                ME.controls(CREATURE, 1),
                advance_to(1, TurnStep::End),
                Resolve,
                ME.controls(CREATURE, 1),
            ]),
        // Griselbrand has haste from Sneak Attack, so it can pay 7 life for seven cards the turn
        // it arrives, and it is sacrificed at the beginning of the end step.
        Scenario::new(
            "Sneak Attack puts Griselbrand: seven cards for 7 life, sacrificed at the end step",
        )
        .interaction(&[Card::Griselbrand])
        .battlefield(P0, &[SNEAK, Card::Mountain])
        .hand(P0, &[Card::Griselbrand])
        .library(P0, &[Card::Plains; 8])
        .actions(&[
            ME.activates(SNEAK, 0),
            Resolve,
            ME.picks_up_to(Card::Griselbrand),
            ME.controls(Card::Griselbrand, 1),
            ME.activates(Card::Griselbrand, 0),
            Resolve,
            ME.life(13),
            ME.has_cards(Zone::Hand, 7),
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.done_attacking(),
            advance_to(1, TurnStep::End),
            Resolve,
            ME.has(Zone::Graveyard, Card::Griselbrand, 1),
            ME.controls(Card::Griselbrand, 0),
        ]),
    ];
}
