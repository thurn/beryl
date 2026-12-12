// Generated from the card store by `just card header`: notes go below the end marker.
//! Fogwalker {1}{U}
//! Creature — Spirit, 1/3
//!
//! Skulk (This creature can't be blocked by creatures with greater power.)
//! When this creature enters, target creature an opponent controls doesn't untap during its
//! controller's next untap step.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Fogwalker
    .keywords(Keywords::SKULK)
    .abilities(&[
        when_enters(&skip_next_untap(target())).target(&TargetSpec::one(
            TargetKind::Permanent,
            Filter::All(&[
                Filter::Types(Types::CREATURE),
                Filter::Whose(&Players::EachOpponent),
            ]),
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const FOGWALKER: &str = Card::Fogwalker;

    pub const SCENARIOS: &[Scenario] = &[
        // The mark is read in the target's controller's next untap step only: tapped stays
        // tapped through it and untaps in the one after.
        Scenario::new("Fogwalker keeps a tapped creature tapped through its next untap step")
            .battlefield(P0, &[Card::Island, Card::Island])
            .hand(P0, &[FOGWALKER])
            .permanents(P1, &[Permanent::new(Prop::Vanilla).tapped()])
            .library(P0, &[Card::Island; 3])
            .library(P1, &[Card::Island; 3])
            .actions(&[
                ME.casts(FOGWALKER),
                Resolve,
                Resolve,
                advance_to(2, TurnStep::PrecombatMain),
                THEM.tapped(Prop::Vanilla, 1),
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.answers(DecisionKind::Attacker, Pick::Done),
                advance_to(4, TurnStep::PrecombatMain),
                THEM.tapped(Prop::Vanilla, 0),
            ]),
        // An untapped target is unaffected: the mark doesn't tap it.
        Scenario::new("Fogwalker leaves an untapped creature untapped")
            .battlefield(P0, &[Card::Island, Card::Island])
            .hand(P0, &[FOGWALKER])
            .battlefield(P1, &[Prop::Vanilla])
            .library(P0, &[Card::Island; 3])
            .library(P1, &[Card::Island; 3])
            .actions(&[
                ME.casts(FOGWALKER),
                Resolve,
                Resolve,
                advance_to(2, TurnStep::PrecombatMain),
                THEM.tapped(Prop::Vanilla, 0),
            ]),
        // Skulk: Balduvian Bears (power 2) can't block Fogwalker (power 1), another Fogwalker
        // (power 1) can.
        Scenario::new("Fogwalker can't be blocked by a creature with greater power")
            .battlefield(P0, &[FOGWALKER])
            .battlefield(P1, &[Card::BalduvianBears, FOGWALKER])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(FOGWALKER),
                THEM.deciding(DecisionKind::Blocker, 2),
                Action::choose(P1, DecisionKind::Blocker, FOGWALKER),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(20),
            ]),
    ];
}
