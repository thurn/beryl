// Generated from the card store by `just card header`: notes go below the end marker.
//! Stormchaser's Talent {U}
//! Enchantment — Class
//!
//! (Gain the next level as a sorcery to add its ability.)
//! When this Class enters, create a 1/1 blue and red Otter creature token with prowess.
//! {3}{U}: Level 2
//! When this Class becomes level 2, return target instant or sorcery card from your graveyard to
//! your hand.
//! {5}{U}: Level 3
//! Whenever you cast an instant or sorcery spell, create a 1/1 blue and red Otter creature token
//! with prowess.
// End of the generated card header.

use crate::prelude::*;

pub static OTTER: CardDef = Token::OtterToken.abilities(&[Ability::prowess()]).card();

pub static CARD: CardDef = Printed::StormchasersTalent
    .abilities(&[
        when_enters(&create_tokens(you(), &OTTER, 1)),
        Ability::level(2, Cost::mana(mana("{3}{U}"))),
        Ability::becomes_class_level::<2>()
            .target(&TargetSpec::graveyard_card(Filter::All(&[
                instant_or_sorcery(),
                yours(),
            ])))
            .effect(&return_to_hand(target())),
        Ability::level(3, Cost::mana(mana("{5}{U}"))),
        Ability::triggered(&Trigger::casts(Players::You, instant_or_sorcery()))
            .at_class_level(3)
            .effect(&create_tokens(you(), &OTTER, 1)),
    ])
    .card()
    .creating(&[&OTTER]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    const CLASS: &str = Card::StormchasersTalent;
    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Stormchaser's Otter has prowess until end of turn")
            .hand(P0, &[CLASS, Prop::UntargetedSpell])
            .battlefield(P0, &[Card::Island; 4])
            .library(P0, &[Card::Island; 20])
            .library(P1, &[Card::Island; 20])
            .actions(&[
                ME.casts(CLASS),
                Resolve,
                Resolve,
                ME.casts(Prop::UntargetedSpell),
                Resolve,
                Resolve,
                ME.token_pt("Otter Token", 2, 2),
                advance_to(2, TurnStep::Upkeep),
                ME.token_pt("Otter Token", 1, 1),
            ]),
        Scenario::new("Stormchaser's Talent gains levels two and three")
            .battlefield(
                P0,
                &[
                    CLASS,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .graveyard(P0, &[Card::Counterspell, Card::Oust, Card::Island])
            .library(P0, &[Card::Island; 5])
            .library(P1, &[Card::Island; 5])
            .actions(&[
                ME.activates(CLASS, 1),
                Resolve,
                ME.targets(Card::Counterspell),
                Resolve,
                ME.has(Zone::Hand, Card::Counterspell, 1),
                ME.activates(CLASS, 3),
                Resolve,
            ]),
        Scenario::new(
            "Level 3 Stormchaser's Talent with Monastery Mentor makes an Otter and a Monk",
        )
        .interaction(&[Card::MonasteryMentor])
        .battlefield(
            P0,
            &[
                CLASS,
                Card::MonasteryMentor,
                Card::Island,
                Card::Island,
                Card::Island,
                Card::Island,
                Card::Island,
                Card::Island,
                Card::Island,
                Card::Island,
                Card::Island,
                Card::Island,
                Card::Island,
                Card::Island,
                Card::Island,
            ],
        )
        .hand(P0, &[Prop::UntargetedSpell])
        .library(P0, &[Card::Island; 10])
        .library(P1, &[Card::Island; 10])
        .actions(&[
            ME.activates(CLASS, 1),
            Resolve,
            ME.activates(CLASS, 3),
            Resolve,
            ME.casts(Prop::UntargetedSpell),
            ME.chooses(DecisionKind::TriggerOrder, CLASS),
            ME.chooses(DecisionKind::TriggerOrder, Card::MonasteryMentor),
            Resolve,
            Resolve,
            Resolve,
            Resolve,
            ME.controls("Otter Token", 1),
            ME.controls("Monk Token", 1),
        ]),
    ];
}
