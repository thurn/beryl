// Generated from the card store by `just card header`: notes go below the end marker.
//! Ugin's Labyrinth
//! Land
//!
//! Imprint — When this land enters, you may exile a colorless card with mana value 7 or greater
//! from your hand.
//! {T}: Add {C}. If a card is exiled with this land, add {C}{C} instead.
//! {T}: Return the exiled card to its owner's hand.
// End of the generated card header.

use crate::prelude::*;

static IMPRINTABLE: Filter =
    Filter::All(&[Filter::Colorless, Filter::Not(&Filter::ManaValueAtMost(6))]);

static A_CARD_IS_EXILED: Condition = Condition::Compare(
    Amount::Count(&exiled_with_this()),
    Comparison::AtLeast,
    Amount::Fixed(1),
);

static COLORLESS_MANA: Amount = Amount::If {
    condition: &A_CARD_IS_EXILED,
    then: &Amount::Fixed(2),
    otherwise: &Amount::Fixed(1),
};

pub static CARD: CardDef = Printed::UginsLabyrinth
    .abilities(&[
        when_enters(&sequence(&[
            may_choose(
                you(),
                cards_in(Zone::Hand, &you(), IMPRINTABLE),
                Prompt::new(Purpose::Look)
                    .most(1)
                    .places(Place::Exile, Place::None),
            ),
            exile_linked(those()),
        ]))
        .imprint(),
        Ability::mana_of(
            Cost::TAP,
            &[Term::counted(ManaColor::Colorless, COLORLESS_MANA)],
        ),
        Ability::activated(Cost::TAP).effect(&return_to_hand(exiled_with_this())),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const LABYRINTH: &str = Card::UginsLabyrinth;
    const SEVEN: &str = Card::EldraziDevastator;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Ugin's Labyrinth exiles a colorless seven, adds two, and returns it")
            .hand(P0, &[LABYRINTH, SEVEN, Card::KarnLiberated])
            .hand(P1, &[Card::KarnLiberated])
            .actions(&[
                ME.plays(LABYRINTH),
                Resolve,
                ME.yes(),
                ME.picks(SEVEN),
                ME.has(Zone::Exile, SEVEN, 1),
                // Only the Labyrinth's controller exiles: the opponent's colorless seven stays.
                THEM.has(Zone::Hand, Card::KarnLiberated, 1),
                ME.activates(LABYRINTH, 1),
                ME.mana(ManaColor::Colorless, 2),
                ME.tapped(LABYRINTH, 1),
            ]),
        Scenario::new("Ugin's Labyrinth returns the exiled card to its owner's hand")
            .hand(P0, &[LABYRINTH, SEVEN])
            .actions(&[
                ME.plays(LABYRINTH),
                Resolve,
                ME.yes(),
                ME.has(Zone::Exile, SEVEN, 1),
                ME.activates(LABYRINTH, 2),
                ME.has(Zone::Hand, SEVEN, 1),
                ME.has(Zone::Exile, SEVEN, 0),
            ]),
        Scenario::new("Ugin's Labyrinth with no card to exile adds one")
            .hand(P0, &[LABYRINTH, Prop::Vanilla])
            .actions(&[
                ME.plays(LABYRINTH),
                ME.activates(LABYRINTH, 1),
                ME.mana(ManaColor::Colorless, 1),
                ME.tapped(LABYRINTH, 1),
            ]),
        Scenario::new("Ugin's Labyrinth declined imprint adds one")
            .hand(P0, &[LABYRINTH, SEVEN])
            .actions(&[
                ME.plays(LABYRINTH),
                Resolve,
                ME.no(),
                ME.has(Zone::Hand, SEVEN, 1),
                ME.activates(LABYRINTH, 1),
                ME.mana(ManaColor::Colorless, 1),
            ]),
    ];
}
