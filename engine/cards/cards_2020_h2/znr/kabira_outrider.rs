// Generated from the card store by `just card header`: notes go below the end marker.
//! Kabira Outrider {3}{W}
//! Creature — Human Warrior, 3/3
//!
//! When this creature enters, target creature gets +1/+1 until end of turn for each creature in
//! your party. (Your party consists of up to one each of Cleric, Rogue, Warrior, and Wizard.)
// End of the generated card header.

use crate::prelude::*;

static PARTY: Amount = Amount::Party(Players::You);

pub static CARD: CardDef = Printed::KabiraOutrider
    .abilities(&[Ability::triggered(&Trigger::ENTERS)
        .target(&TargetSpec::creature())
        .effect(&modify(
            target(),
            &[Modification::ModifyPtBy(&PARTY, &PARTY)],
            Duration::EndOfTurn,
        ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const KABIRA: &str = Card::KabiraOutrider;
    /// Store-complete vanilla creatures of one party type each: a Cleric, a Rogue, a Wizard and
    /// a Warrior.
    const CLERIC: &str = Card::KeepersOfTheFaith;
    const ROGUE: &str = Card::TritonShorethief;
    const WIZARD: &str = Card::TolarianScholar;
    const WARRIOR: &str = Card::CanyonMinotaur;

    const CAST: [Action; 4] = [ME.casts(KABIRA), Resolve, ME.targets(KABIRA), Resolve];

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Kabira Outrider with a Cleric and a Rogue has a party of three")
            .interaction(&[CLERIC, ROGUE])
            .at(1, P0, TurnStep::PrecombatMain)
            .hand(P0, &[KABIRA])
            .battlefield(
                P0,
                &[
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    CLERIC,
                    ROGUE,
                ],
            )
            .library(P0, &[Card::Plains])
            .library(P1, &[Card::Plains])
            .actions(&[
                CAST[0],
                CAST[1],
                CAST[2],
                CAST[3],
                ME.pt(KABIRA, 6, 6),
                // The bonus lasts until end of turn only.
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(2, TurnStep::PrecombatMain),
                ME.pt(KABIRA, 3, 3),
            ]),
        Scenario::new("Kabira Outrider with a Wizard too has a party of four")
            .interaction(&[CLERIC, ROGUE, WIZARD])
            .at(1, P0, TurnStep::PrecombatMain)
            .hand(P0, &[KABIRA])
            .battlefield(
                P0,
                &[
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    CLERIC,
                    ROGUE,
                    WIZARD,
                ],
            )
            .library(P0, &[Card::Plains])
            .library(P1, &[Card::Plains])
            .actions(&[CAST[0], CAST[1], CAST[2], CAST[3], ME.pt(KABIRA, 7, 7)]),
        Scenario::new("Kabira Outrider counts two Warriors once")
            .interaction(&[WARRIOR])
            .at(1, P0, TurnStep::PrecombatMain)
            .hand(P0, &[KABIRA])
            .battlefield(
                P0,
                &[
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    WARRIOR,
                ],
            )
            .library(P0, &[Card::Plains])
            .library(P1, &[Card::Plains])
            .actions(&[CAST[0], CAST[1], CAST[2], CAST[3], ME.pt(KABIRA, 4, 4)]),
        Scenario::new("Kabira Outrider does not count the opponent's creatures")
            .interaction(&[CLERIC, ROGUE, WIZARD])
            .at(1, P0, TurnStep::PrecombatMain)
            .hand(P0, &[KABIRA])
            .battlefield(
                P0,
                &[Card::Plains, Card::Plains, Card::Plains, Card::Plains],
            )
            .battlefield(P1, &[CLERIC, ROGUE, WIZARD])
            .library(P0, &[Card::Plains])
            .library(P1, &[Card::Plains])
            .actions(&[CAST[0], CAST[1], CAST[2], CAST[3], ME.pt(KABIRA, 4, 4)]),
    ];
}
