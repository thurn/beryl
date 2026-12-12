// Generated from the card store by `just card header`: notes go below the end marker.
//! Zhalfirin Knight {2}{W}
//! Creature — Human Knight, 2/2
//!
//! Flanking (Whenever a creature without flanking blocks this creature, the blocking creature gets
//! -1/-1 until end of turn.)
//! {W}{W}: This creature gains first strike until end of turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ZhalfirinKnight
    .keywords(Keywords::FLANKING)
    .abilities(&[
        Ability::flanking(),
        Ability::activated(Cost::mana(mana("{W}{W}"))).effect(&modify(
            this(),
            &[Modification::AddKeywords(Keywords::FIRST_STRIKE)],
            Duration::EndOfTurn,
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const KNIGHT: &str = Card::ZhalfirinKnight;
    const BEARS: &str = Card::BalduvianBears;
    const CAVALRY: &str = Card::BenalishCavalry;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Zhalfirin Knight blocked by Balduvian Bears shrinks and kills the Bears")
            .interaction(&[BEARS])
            .battlefield(P0, &[KNIGHT])
            .battlefield(P1, &[BEARS])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(KNIGHT),
                THEM.chooses(DecisionKind::Blocker, BEARS),
                advance_to(1, TurnStep::DeclareBlockers),
                stack(1),
                Resolve,
                THEM.pt(BEARS, 1, 1),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.has(Zone::Graveyard, BEARS, 1),
                ME.has(Zone::Battlefield, KNIGHT, 1),
            ]),
        Scenario::new("Zhalfirin Knight blocked by Benalish Cavalry triggers nothing")
            .interaction(&[CAVALRY])
            .battlefield(P0, &[KNIGHT])
            .battlefield(P1, &[CAVALRY])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(KNIGHT),
                THEM.chooses(DecisionKind::Blocker, CAVALRY),
                advance_to(1, TurnStep::DeclareBlockers),
                stack(0),
                THEM.pt(CAVALRY, 2, 2),
                advance_to(1, TurnStep::EndOfCombat),
                ME.has(Zone::Graveyard, KNIGHT, 1),
                THEM.has(Zone::Graveyard, CAVALRY, 1),
            ]),
        Scenario::new("Zhalfirin Knight with first strike kills a shrunken 3/3 blocker unharmed")
            .battlefield(P0, &[KNIGHT, Card::Plains, Card::Plains])
            .battlefield(P1, &[Prop::GreenWhiteCreature])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(KNIGHT),
                ME.passes(),
                THEM.chooses(DecisionKind::Blocker, Prop::GreenWhiteCreature),
                advance_to(1, TurnStep::DeclareBlockers),
                stack(1),
                Resolve,
                THEM.pt(Prop::GreenWhiteCreature, 2, 2),
                ME.activates(KNIGHT, 1),
                Resolve,
                advance_to(1, TurnStep::EndOfCombat),
                THEM.has(Zone::Graveyard, Prop::GreenWhiteCreature, 1),
                ME.has(Zone::Battlefield, KNIGHT, 1),
            ]),
    ];
}
