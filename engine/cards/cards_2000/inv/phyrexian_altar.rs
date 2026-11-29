// Generated from the card store by `just card header`: notes go below the end marker.
//! Phyrexian Altar {3}
//! Artifact
//!
//! Sacrifice a creature: Add one mana of any color.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::PhyrexianAltar
    .abilities(&[Ability::mana(
        Cost::part(&CostPart::sacrifice(Filter::Types(Types::CREATURE))),
        ManaSet::any_color(1),
    )])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 111.6 treats a token on the battlefield as a permanent, so it can be sacrificed.
        Scenario::new("The Altar sacrifices a creature token for mana")
            .interaction(&[Card::MotherOfRunes, Card::StaffOfTheStoryteller])
            .battlefield(P0, &[Card::PhyrexianAltar, Card::StaffOfTheStoryteller])
            .permanents(P0, &[Permanent::token("Spirit Token")])
            .hand(P0, &[Card::MotherOfRunes])
            .actions(&[
                ME.casts(Card::MotherOfRunes),
                Resolve,
                ME.controls("Spirit Token", 0),
                ME.controls(Card::MotherOfRunes, 1),
            ]),
        // CR 603.3 puts the waiting death trigger on the stack after casting the spell.
        Scenario::new("Blood Artist triggers after a creature pays for a spell")
            .interaction(&[Card::BloodArtist, Card::MotherOfRunes])
            .battlefield(
                P0,
                &[Card::PhyrexianAltar, Card::BloodArtist, Prop::Vanilla],
            )
            .hand(P0, &[Card::MotherOfRunes])
            .actions(&[
                ME.casts(Card::MotherOfRunes),
                ME.picks(Prop::Vanilla),
                ME.chooses_color(Colors::WHITE),
                ME.answers(DecisionKind::PaymentPlan, Pick::Plan { i: 0 }),
                ME.targets_player(THEM),
                stack(2),
                Resolve,
                THEM.life(19),
                ME.life(21),
                Resolve,
                ME.controls(Card::MotherOfRunes, 1),
            ]),
    ];
}
