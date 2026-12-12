// Generated from the card store by `just card header`: notes go below the end marker.
//! Sylvan Caryatid {1}{G}
//! Creature — Plant, 0/3
//!
//! Defender, hexproof
//! {T}: Add one mana of any color.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SylvanCaryatid
    .keywords(Keywords::DEFENDER.union(Keywords::HEXPROOF))
    .abilities(&[Ability::tap_for_mana(ManaSet::any_color(1))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const CARYATID: &str = Card::SylvanCaryatid;

    pub const SCENARIOS: &[Scenario] = &[
        // Defender: the Caryatid is not offered as an attacker, only Prop::Vanilla is (and no
        // attack). On the opponent's turn it blocks.
        Scenario::new("Sylvan Caryatid is not offered as an attacker but blocks")
            .battlefield(P0, &[CARYATID, Prop::Vanilla])
            .battlefield(P1, &[Prop::Vanilla])
            .library(P0, &[Card::Forest; 3])
            .library(P1, &[Card::Forest; 3])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.deciding(DecisionKind::Attacker, 2),
                ME.attacks_with(Prop::Vanilla),
                THEM.answers(DecisionKind::Blocker, Pick::Done),
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.passes(),
                THEM.attacks_with(Prop::Vanilla),
                Action::choose(P0, DecisionKind::Blocker, CARYATID),
                advance_to(2, TurnStep::EndOfCombat),
                ME.has(Zone::Battlefield, CARYATID, 1),
                THEM.has(Zone::Battlefield, Prop::Vanilla, 1),
                ME.life(20),
            ]),
        // Hexproof: an opponent's Prop::Removal has one legal target, the other creature, so it is
        // chosen without a decision.
        Scenario::new("Sylvan Caryatid can't be targeted by an opponent's spell")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[CARYATID, Prop::Vanilla])
            .battlefield(P1, &[Card::Island; 3])
            .hand(P1, &[Prop::Removal])
            .actions(&[
                THEM.casts(Prop::Removal),
                Resolve,
                ME.controls(CARYATID, 1),
                ME.controls(Prop::Vanilla, 0),
            ]),
        // The mana ability makes mana of any color: it pays for a green-white spell with a
        // Forest.
        Scenario::new("Sylvan Caryatid taps for the color a spell needs")
            .battlefield(P0, &[CARYATID, Card::Forest])
            .hand(P0, &[Prop::GreenWhiteCreature])
            .actions(&[
                ME.casts(Prop::GreenWhiteCreature),
                Resolve,
                ME.tapped(CARYATID, 1),
                ME.tapped(Card::Forest, 1),
                ME.controls(Prop::GreenWhiteCreature, 1),
            ]),
    ];
}
