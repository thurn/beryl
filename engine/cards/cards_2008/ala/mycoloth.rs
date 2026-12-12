// Generated from the card store by `just card header`: notes go below the end marker.
//! Mycoloth {3}{G}{G}
//! Creature — Fungus, 4/4
//!
//! Devour 2 (As this creature enters, you may sacrifice any number of creatures. It enters with
//! twice that many +1/+1 counters on it.)
//! At the beginning of your upkeep, create a 1/1 green Saproling creature token for each +1/+1
//! counter on this creature.
// End of the generated card header.

use crate::prelude::*;

/// The 1/1 green Saproling creature token.
pub static SAPROLING: CardDef = Token::SaprolingToken.card();

pub static CARD: CardDef = Printed::Mycoloth
    .abilities(&[
        Ability::devour(2),
        Ability::triggered(&Trigger::step(TurnStep::Upkeep, Players::You)).effect(
            &Effect::CreateTokens {
                player: you(),
                token: &SAPROLING,
                count: Amount::Counters(Objects::This, CounterKind::PlusOne),
            },
        ),
    ])
    .card()
    .creating(&[&SAPROLING]);
#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const MYCOLOTH: &str = Card::Mycoloth;
    const SAPROLING_NAME: &str = super::SAPROLING.name;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Mycoloth devouring two creatures makes a Saproling for each counter")
            .hand(P0, &[MYCOLOTH])
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Prop::Vanilla,
                    Prop::Vanilla,
                ],
            )
            .actions(&[
                ME.casts(MYCOLOTH),
                Resolve,
                ME.picks_up_to(Prop::Vanilla),
                ME.picks_up_to(Prop::Vanilla),
                ME.controls(Prop::Vanilla, 0),
                ME.counters(MYCOLOTH, CounterKind::PlusOne, 4),
                ME.pt(MYCOLOTH, 8, 8),
                advance_to(3, TurnStep::Upkeep),
                stack(1),
                Resolve,
                ME.controls(SAPROLING_NAME, 4),
            ]),
        Scenario::new("Mycoloth devouring nothing makes no Saprolings")
            .hand(P0, &[MYCOLOTH])
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Prop::Vanilla,
                ],
            )
            .actions(&[
                ME.casts(MYCOLOTH),
                Resolve,
                ME.done_picking(),
                ME.controls(Prop::Vanilla, 1),
                ME.counters(MYCOLOTH, CounterKind::PlusOne, 0),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(3, TurnStep::Upkeep),
                stack(1),
                Resolve,
                ME.controls(SAPROLING_NAME, 0),
            ]),
    ];
}
