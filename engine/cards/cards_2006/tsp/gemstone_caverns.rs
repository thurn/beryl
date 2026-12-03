// Generated from the card store by `just card header`: notes go below the end marker.
//! Gemstone Caverns
//! Legendary Land
//!
//! If this card is in your opening hand and you're not the starting player, you may begin the game
//! with Gemstone Caverns on the battlefield with a luck counter on it. If you do, exile a card from
//! your hand.
//! {T}: Add {C}. If Gemstone Caverns has a luck counter on it, instead add one mana of any color.
// End of the generated card header.

use crate::prelude::*;

static NOT_STARTING_PLAYER: Condition = Condition::Not(&Condition::StartingPlayer(Players::You));

static BEGIN_ON_BATTLEFIELD: PutOnto = PutOnto {
    objects: Objects::This,
    under: None,
    tapped: false,
    linked: false,
    attacking: None,
    counters: Some((CounterKind::Luck, 1)),
};

static HAS_LUCK_COUNTER: Condition = Condition::Compare(
    Amount::Counters(Objects::This, CounterKind::Luck),
    Comparison::AtLeast,
    Amount::Fixed(1),
);

/// With a luck counter the first term makes no mana and the second makes one mana of any color;
/// without one, the first makes {C} and the second nothing.
static MANA: [Term; 2] = [
    Term {
        kinds: Kinds::Fixed(1 << ManaColor::Colorless as u8),
        amount: Amount::If {
            condition: &HAS_LUCK_COUNTER,
            then: &Amount::Fixed(0),
            otherwise: &Amount::Fixed(1),
        },
        uniform: false,
    },
    Term {
        kinds: Kinds::Fixed(0b1_1111),
        amount: Amount::If {
            condition: &HAS_LUCK_COUNTER,
            then: &Amount::Fixed(1),
            otherwise: &Amount::Fixed(0),
        },
        uniform: true,
    },
];

pub static CARD: CardDef = Printed::GemstoneCaverns
    .abilities(&[
        Ability::opening_hand(&OpeningHand {
            only_if: Some(&NOT_STARTING_PLAYER),
            action: &sequence(&[
                put_onto_battlefield(&BEGIN_ON_BATTLEFIELD),
                choose(
                    you(),
                    cards_in(Zone::Hand, &you(), Filter::Any),
                    Prompt::new(Purpose::Choose)
                        .most(1)
                        .places(Place::Exile, Place::None),
                ),
                exile(those()),
            ]),
        }),
        Ability::mana_of(Cost::TAP, &MANA),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const CAVERNS: &str = Card::GemstoneCaverns;
    const ISLAND: &str = Card::Island;
    const SPARE: &str = Prop::Vanilla;

    const HAND: &[&str] = &[
        CAVERNS, SPARE, SPARE, ISLAND, ISLAND, ISLAND, ISLAND, ISLAND,
    ];

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Gemstone Caverns begins on the battlefield on the draw and exiles a card")
            .pregame(P1)
            .library(P0, HAND)
            .library(P1, &[ISLAND; 8])
            .actions(&[
                Action::answer(P1, DecisionKind::KeepOrMulligan, Pick::Keep),
                Action::answer(P0, DecisionKind::KeepOrMulligan, Pick::Keep),
                ME.picks_up_to(CAVERNS),
                ME.picks(SPARE),
                ME.controls(CAVERNS, 1),
                ME.has(Zone::Hand, CAVERNS, 0),
                ME.has(Zone::Exile, SPARE, 1),
                ME.has(Zone::Hand, SPARE, 1),
                ME.has_cards(Zone::Hand, 5),
                ME.tapped(CAVERNS, 0),
                advance_to(2, TurnStep::PrecombatMain),
                ME.tapped(CAVERNS, 0),
                ME.counters(CAVERNS, CounterKind::Luck, 1),
                ME.plays(ISLAND),
                ME.activates(CAVERNS, 1),
                ME.chooses_color(Colors::GREEN),
                ME.mana(ManaColor::Green, 1),
                ME.mana(ManaColor::Colorless, 0),
            ]),
        Scenario::new("Gemstone Caverns can stay in the opening hand on the draw")
            .pregame(P1)
            .library(P0, HAND)
            .library(P1, &[ISLAND; 8])
            .actions(&[
                Action::answer(P1, DecisionKind::KeepOrMulligan, Pick::Keep),
                Action::answer(P0, DecisionKind::KeepOrMulligan, Pick::Keep),
                ME.done_picking(),
                ME.controls(CAVERNS, 0),
                ME.has(Zone::Hand, CAVERNS, 1),
                ME.has(Zone::Exile, SPARE, 0),
                ME.has(Zone::Hand, SPARE, 2),
                ME.has_cards(Zone::Hand, 7),
            ]),
        // Two cards act from one opening hand: both are offered on one screen, and the
        // actions are taken in the order the engine offered them, the Leyline's first.
        Scenario::new("Gemstone Caverns and Leyline of the Void both begin on the battlefield")
            .interaction(&[Card::LeylineOfTheVoid])
            .pregame(P1)
            .library(
                P0,
                &[
                    CAVERNS,
                    Card::LeylineOfTheVoid,
                    SPARE,
                    ISLAND,
                    ISLAND,
                    ISLAND,
                    ISLAND,
                    ISLAND,
                ],
            )
            .library(P1, &[ISLAND; 8])
            .actions(&[
                Action::answer(P1, DecisionKind::KeepOrMulligan, Pick::Keep),
                Action::answer(P0, DecisionKind::KeepOrMulligan, Pick::Keep),
                ME.picks_up_to(Card::LeylineOfTheVoid),
                ME.picks_up_to(CAVERNS),
                ME.picks(SPARE),
                ME.controls(CAVERNS, 1),
                ME.controls(Card::LeylineOfTheVoid, 1),
                ME.has(Zone::Exile, SPARE, 1),
                ME.has_cards(Zone::Hand, 4),
            ]),
        Scenario::new("Gemstone Caverns is not offered to the starting player")
            .pregame(P0)
            .library(P0, HAND)
            .library(P1, &[ISLAND; 8])
            .actions(&[
                Action::answer(P0, DecisionKind::KeepOrMulligan, Pick::Keep),
                Action::answer(P1, DecisionKind::KeepOrMulligan, Pick::Keep),
                ME.controls(CAVERNS, 0),
                ME.has(Zone::Hand, CAVERNS, 1),
                ME.plays(CAVERNS),
                ME.activates(CAVERNS, 1),
                ME.mana(ManaColor::Colorless, 1),
            ]),
        Scenario::new("Gemstone Caverns begins on the battlefield for the second player")
            .pregame(P0)
            .library(P0, &[ISLAND; 8])
            .library(P1, HAND)
            .actions(&[
                Action::answer(P0, DecisionKind::KeepOrMulligan, Pick::Keep),
                Action::answer(P1, DecisionKind::KeepOrMulligan, Pick::Keep),
                THEM.picks_up_to(CAVERNS),
                THEM.picks(SPARE),
                THEM.controls(CAVERNS, 1),
                THEM.has(Zone::Exile, SPARE, 1),
                ME.controls(CAVERNS, 0),
            ]),
        // Blood Moon makes Caverns a Mountain that has lost its own mana ability, so it taps for
        // {R} and asks for no color. Its luck counter is not an ability, so it stays.
        Scenario::new("Gemstone Caverns under Blood Moon taps for red and keeps its luck counter")
            .interaction(&[Card::BloodMoon, Card::LightningBolt])
            .hand(P0, &[Card::LightningBolt])
            .permanents(
                P0,
                &[
                    Permanent::new(Card::BloodMoon),
                    Permanent::new(CAVERNS).counters(CounterKind::Luck, 1),
                ],
            )
            .actions(&[
                ME.has_subtype(CAVERNS, Subtype::Mountain, true),
                ME.counters(CAVERNS, CounterKind::Luck, 1),
                ME.casts(Card::LightningBolt),
                ME.targets_player(THEM),
                Resolve,
                ME.tapped(CAVERNS, 1),
                THEM.life(17),
            ]),
        // Two Caverns both begin on the battlefield, each exiling a card. They are the same
        // card, so the legend rule's choice asks nothing, and one goes to the graveyard before
        // either can be tapped for mana.
        Scenario::new(
            "two Gemstone Caverns beginning on the battlefield leave one before any mana",
        )
        .pregame(P1)
        .library(
            P0,
            &[
                CAVERNS, CAVERNS, SPARE, SPARE, ISLAND, ISLAND, ISLAND, ISLAND,
            ],
        )
        .library(P1, &[ISLAND; 8])
        .actions(&[
            Action::answer(P1, DecisionKind::KeepOrMulligan, Pick::Keep),
            Action::answer(P0, DecisionKind::KeepOrMulligan, Pick::Keep),
            ME.picks_up_to(CAVERNS),
            ME.picks_up_to(CAVERNS),
            ME.picks(SPARE),
            ME.picks(SPARE),
            ME.controls(CAVERNS, 1),
            ME.has(Zone::Graveyard, CAVERNS, 1),
            ME.has(Zone::Exile, SPARE, 2),
            ME.tapped(CAVERNS, 0),
            ME.counters(CAVERNS, CounterKind::Luck, 1),
        ]),
    ];
}
