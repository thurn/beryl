// Generated from the card store by `just card header`: notes go below the end marker.
//! Leyline of the Void {2}{B}{B}
//! Enchantment
//!
//! If this card is in your opening hand, you may begin the game with it on the battlefield.
//! If a card would be put into an opponent's graveyard from anywhere, exile it instead.
// End of the generated card header.

use crate::prelude::*;

static BEGIN_ON_BATTLEFIELD: PutOnto = PutOnto {
    objects: Objects::This,
    under: None,
    tapped: false,
    linked: false,
    attacking: None,
    counters: None,
};

pub static CARD: CardDef = Printed::LeylineOfTheVoid
    .abilities(&[
        Ability::opening_hand(&OpeningHand {
            only_if: None,
            action: &put_onto_battlefield(&BEGIN_ON_BATTLEFIELD),
        }),
        Ability::replacing(&Replacement::put_into(
            &Filter::Owned(&Players::EachOpponent),
            Zone::Graveyard,
            Zone::Exile,
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const LEYLINE: &str = Card::LeylineOfTheVoid;
    const ISLAND: &str = Card::Island;

    const HAND: &[&str] = &[
        LEYLINE, ISLAND, ISLAND, ISLAND, ISLAND, ISLAND, ISLAND, ISLAND,
    ];

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new(
            "a Leyline of the Void in the opening hand begins on the battlefield on the play",
        )
        .pregame(P0)
        .library(P0, HAND)
        .library(P1, &[ISLAND; 8])
        .actions(&[
            Action::answer(P0, DecisionKind::KeepOrMulligan, Pick::Keep),
            Action::answer(P1, DecisionKind::KeepOrMulligan, Pick::Keep),
            ME.has(Zone::Hand, LEYLINE, 1),
            ME.picks_up_to(LEYLINE),
            ME.controls(LEYLINE, 1),
            ME.tapped(LEYLINE, 0),
            ME.has(Zone::Hand, LEYLINE, 0),
        ]),
        Scenario::new(
            "a Leyline of the Void in the opening hand begins on the battlefield on the draw",
        )
        .pregame(P1)
        .library(P0, HAND)
        .library(P1, &[ISLAND; 8])
        .actions(&[
            Action::answer(P1, DecisionKind::KeepOrMulligan, Pick::Keep),
            Action::answer(P0, DecisionKind::KeepOrMulligan, Pick::Keep),
            ME.picks_up_to(LEYLINE),
            ME.controls(LEYLINE, 1),
            ME.tapped(LEYLINE, 0),
            ME.has(Zone::Hand, LEYLINE, 0),
        ]),
        Scenario::new("a Leyline of the Void can stay in the opening hand on the play")
            .pregame(P0)
            .library(P0, HAND)
            .library(P1, &[ISLAND; 8])
            .actions(&[
                Action::answer(P0, DecisionKind::KeepOrMulligan, Pick::Keep),
                Action::answer(P1, DecisionKind::KeepOrMulligan, Pick::Keep),
                ME.done_picking(),
                ME.controls(LEYLINE, 0),
                ME.has(Zone::Hand, LEYLINE, 1),
            ]),
        Scenario::new("a Leyline of the Void can stay in the opening hand on the draw")
            .pregame(P1)
            .library(P0, HAND)
            .library(P1, &[ISLAND; 8])
            .actions(&[
                Action::answer(P1, DecisionKind::KeepOrMulligan, Pick::Keep),
                Action::answer(P0, DecisionKind::KeepOrMulligan, Pick::Keep),
                ME.done_picking(),
                ME.controls(LEYLINE, 0),
                ME.has(Zone::Hand, LEYLINE, 1),
            ]),
        Scenario::new("a Leyline of the Void in the opponent's opening hand begins on their side")
            .pregame(P0)
            .library(P0, &[ISLAND; 8])
            .library(P1, HAND)
            .actions(&[
                Action::answer(P0, DecisionKind::KeepOrMulligan, Pick::Keep),
                Action::answer(P1, DecisionKind::KeepOrMulligan, Pick::Keep),
                THEM.picks_up_to(LEYLINE),
                THEM.controls(LEYLINE, 1),
                ME.controls(LEYLINE, 0),
            ]),
        // The Sphinx is exiled, being owned by the opponent. Get Lost is the Leyline
        // controller's own card, so it goes to their graveyard.
        Scenario::new("Leyline of the Void exiles an opponent's card but not its controller's")
            .interaction(&[Card::GetLost, Card::SphinxOfFalseConclusions])
            .battlefield(P0, &[LEYLINE, Card::Plains, Card::Plains])
            .hand(P0, &[Card::GetLost])
            .battlefield(P1, &[Card::SphinxOfFalseConclusions])
            .actions(&[
                ME.casts(Card::GetLost),
                ME.targets(Card::SphinxOfFalseConclusions),
                Resolve,
                THEM.has(Zone::Exile, Card::SphinxOfFalseConclusions, 1),
                THEM.has(Zone::Graveyard, Card::SphinxOfFalseConclusions, 0),
                ME.has(Zone::Graveyard, Card::GetLost, 1),
            ]),
    ];
}
