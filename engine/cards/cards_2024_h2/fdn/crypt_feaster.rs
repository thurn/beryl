// Generated from the card store by `just card header`: notes go below the end marker.
//! Crypt Feaster {3}{B}
//! Creature — Zombie, 3/4
//!
//! Menace (This creature can't be blocked except by two or more creatures.)
//! Threshold — Whenever this creature attacks, if there are seven or more cards in your graveyard,
//! this creature gets +2/+0 until end of turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::CryptFeaster
    .keywords(Keywords::MENACE)
    .abilities(&[whenever_attacks(&modify(
        Objects::This,
        &[Modification::ModifyPt(2, 0)],
        Duration::EndOfTurn,
    ))
    .only_if(&Condition::Compare(
        Amount::Count(&graveyard_of(&Players::You)),
        Comparison::AtLeast,
        Amount::Fixed(7),
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const FEASTER: &str = Card::CryptFeaster;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Seven cards in the graveyard make the attacking Feaster 5/4")
            .battlefield(P0, &[FEASTER])
            .graveyard(P0, &[Card::Island; 7])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(FEASTER),
                advance_to(1, TurnStep::DeclareAttackers),
                Resolve,
                ME.pt(FEASTER, 5, 4),
                advance_to(2, TurnStep::Upkeep),
                ME.pt(FEASTER, 3, 4),
            ]),
        Scenario::new("Six cards in the graveyard leave the attacking Feaster 3/4")
            .battlefield(P0, &[FEASTER])
            .graveyard(P0, &[Card::Island; 6])
            .graveyard(P1, &[Card::Island; 4])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(FEASTER),
                advance_to(1, TurnStep::DeclareAttackers),
                ME.pt(FEASTER, 3, 4),
            ]),
    ];
}
