// Generated from the card store by `just card header`: notes go below the end marker.
//! Hero of Bladehold {2}{W}{W}
//! Creature — Human Knight, 3/4
//!
//! Battle cry (Whenever this creature attacks, each other attacking creature gets +1/+0 until end
//! of turn.)
//! Whenever this creature attacks, create two 1/1 white Soldier creature tokens that are tapped and
//! attacking.
// End of the generated card header.

use crate::prelude::*;

pub static SOLDIER: CardDef = Token::SoldierToken.card();

pub static CARD: CardDef = Printed::HeroOfBladehold
    .abilities(&[
        Ability::battle_cry(),
        Ability::triggered(&Trigger::ATTACKS).effect(&create_attacking_tokens(
            Players::You,
            &SOLDIER,
            2,
            Players::EachOpponent,
        )),
    ])
    .card()
    .creating(&[&SOLDIER]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const HERO: &str = Card::HeroOfBladehold;
    const SOLDIER: &str = "Soldier Token";

    /// Hero's attack trigger of ability `ix` ("battle cry" is 0, the tokens 1).
    const fn first_on_stack(ix: u8) -> Action {
        ME.answers(
            DecisionKind::TriggerOrder,
            Pick::Trigger {
                card: HERO,
                ability: ix,
            },
        )
    }

    pub const SCENARIOS: &[Scenario] = &[
        // The token trigger is put on the stack first, so the battle cry resolves first and
        // the Soldiers, entering afterwards, stay 1/1: 3 + 1 + 1.
        Scenario::new("Hero of Bladehold: battle cry resolving first leaves the Soldiers 1/1")
            .battlefield(P0, &[HERO])
            .library(P0, &[Card::Plains])
            .library(P1, &[Card::Plains])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(HERO),
                first_on_stack(1),
                Resolve,
                Resolve,
                ME.attacking(SOLDIER, 2),
                ME.tapped(SOLDIER, 2),
                ME.token_pt(SOLDIER, 1, 1),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(15),
            ]),
        // The battle cry is put on the stack first, so the tokens arrive first and each
        // gets +1/+0: 3 + 2 + 2.
        Scenario::new("Hero of Bladehold: the tokens arriving first each get battle cry's +1/+0")
            .battlefield(P0, &[HERO])
            .library(P0, &[Card::Plains])
            .library(P1, &[Card::Plains])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(HERO),
                first_on_stack(0),
                Resolve,
                Resolve,
                ME.token_pt(SOLDIER, 2, 1),
                ME.pt(HERO, 3, 4),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(13),
            ]),
    ];
}
