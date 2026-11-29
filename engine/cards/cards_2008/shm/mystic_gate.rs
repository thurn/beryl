// Generated from the card store by `just card header`: notes go below the end marker.
//! Mystic Gate
//! Land
//!
//! {T}: Add {C}.
//! {W/U}, {T}: Add {W}{W}, {W}{U}, or {U}{U}.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::MysticGate
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::Colorless)),
        Ability::mana_of(
            Cost::of(mana("{W/U}"), &[CostPart::TAP]),
            &[Term::each_of(
                (1 << ManaColor::White.index()) | (1 << ManaColor::Blue.index()),
                2,
            )],
        ),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 605.3a permits a mana ability to be activated while paying a spell's cost.
        Scenario::new("Mystic Gate filters one white mana into two")
            .interaction(&[Card::WhiteKnight])
            .battlefield(P0, &[Card::MysticGate, Card::Plains])
            .hand(P0, &[Card::WhiteKnight])
            .actions(&[
                ME.casts(Card::WhiteKnight),
                ME.tapped(Card::MysticGate, 1),
                ME.tapped(Card::Plains, 1),
                Resolve,
                ME.controls(Card::WhiteKnight, 1),
            ]),
        Scenario::new("Mystic Gate filters one blue mana into two")
            .interaction(&[Card::Dandan])
            .battlefield(P0, &[Card::MysticGate, Card::Island])
            .hand(P0, &[Card::Dandan])
            .actions(&[
                ME.casts(Card::Dandan),
                ME.tapped(Card::MysticGate, 1),
                ME.tapped(Card::Island, 1),
                Resolve,
                ME.controls(Card::Dandan, 1),
            ]),
        // CR 305.7 removes the land's abilities and gives it the Mountain mana ability.
        Scenario::new("Blood Moon makes Mystic Gate a Mountain")
            .interaction(&[Card::BloodMoon, Card::MotherOfRunes])
            .battlefield(P0, &[Card::MysticGate, Card::BloodMoon])
            .hand(P0, &[Card::MotherOfRunes, Prop::Equipment])
            .actions(&[
                ME.casts(Prop::Equipment),
                ME.tapped(Card::MysticGate, 1),
                Resolve,
                ME.controls(Prop::Equipment, 1),
                ME.has(Zone::Hand, Card::MotherOfRunes, 1),
            ]),
        // Mystic Gate's first ability adds {C}, not {W}: with only Mystic Gate on the
        // battlefield, P0 cannot cast Mother of Runes ({W}), so Priority offers only Pass
        // and playing Island.
        Scenario::new("Mystic Gate cannot cast a white spell by itself")
            .interaction(&[Card::MotherOfRunes])
            .battlefield(P0, &[Card::MysticGate])
            .hand(P0, &[Card::MotherOfRunes, Card::Island])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
    ];
}
