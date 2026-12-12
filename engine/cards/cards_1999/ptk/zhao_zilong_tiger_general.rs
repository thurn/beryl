// Generated from the card store by `just card header`: notes go below the end marker.
//! Zhao Zilong, Tiger General {3}{W}{W}
//! Legendary Creature — Human Soldier Warrior, 3/3
//!
//! Horsemanship (This creature can't be blocked except by creatures with horsemanship.)
//! Whenever Zhao Zilong blocks, it gets +1/+1 until end of turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ZhaoZilongTigerGeneral
    .keywords(Keywords::HORSEMANSHIP)
    .abilities(&[Ability::triggered(&Trigger::BLOCKS).effect(&modify(
        Objects::This,
        &[Modification::ModifyPt(1, 1)],
        Duration::EndOfTurn,
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const ZHAO: &str = Card::ZhaoZilongTigerGeneral;

    pub const SCENARIOS: &[Scenario] = &[
        // The trigger on blocking: Zhao Zilong blocks an attacking Prop::Vanilla and is 4/4.
        Scenario::new("Zhao Zilong gets +1/+1 when it blocks")
            .battlefield(P0, &[ZHAO])
            .battlefield(P1, &[Prop::Vanilla])
            .library(P0, &[Card::Island; 3])
            .library(P1, &[Card::Island; 3])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.answers(DecisionKind::Attacker, Pick::Done),
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.passes(),
                THEM.attacks_with(Prop::Vanilla),
                Action::choose(P0, DecisionKind::Blocker, ZHAO),
                advance_to(2, TurnStep::DeclareBlockers),
                stack(1),
                Resolve,
                ME.pt(ZHAO, 4, 4),
                advance_to(3, TurnStep::Upkeep),
                ME.pt(ZHAO, 3, 3),
            ]),
        // Horsemanship: Balduvian Bears can't block Zhao Zilong.
        Scenario::new("Zhao Zilong can't be blocked by a creature without horsemanship")
            .battlefield(P0, &[ZHAO])
            .battlefield(P1, &[Card::BalduvianBears])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(ZHAO),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(17),
            ]),
    ];
}
