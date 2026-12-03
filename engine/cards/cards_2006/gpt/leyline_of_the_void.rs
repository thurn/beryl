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

/// "A card owned by an opponent": a token is not a card, so it still goes to the graveyard and dies
/// ([CR 111.1], [CR 704.5d]).
///
/// [CR 111.1]: https://yawgatog.com/resources/magic-rules/#R1111
/// [CR 704.5d]: https://yawgatog.com/resources/magic-rules/#R7045d
static OPPONENTS_CARDS: Filter = Filter::All(&[
    Filter::Owned(&Players::EachOpponent),
    Filter::Not(&Filter::Token),
]);

pub static CARD: CardDef = Printed::LeylineOfTheVoid
    .abilities(&[
        Ability::opening_hand(&OpeningHand {
            only_if: None,
            action: &put_onto_battlefield(&BEGIN_ON_BATTLEFIELD),
        }),
        Ability::replacing(&Replacement::put_into(
            &OPPONENTS_CARDS,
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
        // Get Lost destroys the opponent's creature. Leyline exiles it instead, so it never dies,
        // and the only creature card in any graveyard would be none: Reanimate has no target
        // and can't be cast.
        Scenario::new("Leyline of the Void exiles a dying creature and leaves Reanimate no target")
            .interaction(&[Card::GetLost, Card::Reanimate])
            .battlefield(P0, &[LEYLINE, Card::Plains, Card::Plains, Card::Swamp])
            .hand(P0, &[Card::GetLost, Card::Reanimate])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ME.casts(Card::GetLost),
                ME.targets(Prop::Vanilla),
                Resolve,
                THEM.has(Zone::Exile, Prop::Vanilla, 1),
                THEM.has(Zone::Graveyard, Prop::Vanilla, 0),
                THEM.controls(Prop::Vanilla, 0),
                ME.deciding(DecisionKind::Priority, 1),
            ]),
        // A token isn't a card, so Leyline doesn't replace it going to the graveyard: it dies, and
        // Blood Artist's trigger shows that, and then it ceases to exist.
        Scenario::new("a token still dies under Leyline of the Void and ceases to exist")
            .interaction(&[Card::GetLost, Card::BloodArtist, Card::NestInvader])
            .battlefield(
                P0,
                &[LEYLINE, Card::BloodArtist, Card::Plains, Card::Plains],
            )
            .hand(P0, &[Card::GetLost])
            .hand(P1, &[Card::NestInvader])
            .permanents(P1, &[Permanent::token("Eldrazi Spawn Token")])
            .actions(&[
                ME.casts(Card::GetLost),
                ME.targets("Eldrazi Spawn Token"),
                Resolve,
                THEM.controls("Eldrazi Spawn Token", 0),
                THEM.has(Zone::Graveyard, "Eldrazi Spawn Token", 0),
                THEM.has(Zone::Exile, "Eldrazi Spawn Token", 0),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(19),
                ME.life(21),
            ]),
        // Both would replace the Vanilla creature going to its owner's graveyard, and both put it
        // into exile. The engine asks its owner to order replacements only when they lead to
        // different zones, so nothing is asked, and the creature and the spell are exiled.
        Scenario::new("Leyline of the Void and Rest in Peace both exile, and nothing is asked")
            .interaction(&[Card::GetLost, Card::RestInPeace])
            .battlefield(
                P0,
                &[LEYLINE, Card::RestInPeace, Card::Plains, Card::Plains],
            )
            .hand(P0, &[Card::GetLost])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ME.casts(Card::GetLost),
                ME.targets(Prop::Vanilla),
                Resolve,
                THEM.has(Zone::Exile, Prop::Vanilla, 1),
                THEM.has(Zone::Graveyard, Prop::Vanilla, 0),
                ME.has(Zone::Exile, Card::GetLost, 1),
                ME.deciding(DecisionKind::Priority, 1),
            ]),
        // The loot discards the opponent's Oust, which Leyline exiles instead: it was still
        // discarded, so Currency Converter's discard trigger triggers, and it never reached the
        // graveyard, so the trigger finds nothing to exile with the Converter and asks nothing.
        Scenario::new("a card discarded under Leyline of the Void is exiled and still discarded")
            .interaction(&[Card::CurrencyConverter])
            .battlefield(P0, &[LEYLINE])
            .battlefield(
                P1,
                &[Card::CurrencyConverter, Card::Island, Card::Island],
            )
            .hand(P1, &[Card::Oust])
            .library(P1, &[Card::Plains, Card::Plains, Card::Plains])
            .at(2, P1, TurnStep::PrecombatMain)
            .actions(&[
                THEM.activates(Card::CurrencyConverter, 1),
                Resolve,
                THEM.picks(Card::Oust),
                stack(1),
                Resolve,
                THEM.has(Zone::Exile, Card::Oust, 1),
                THEM.has(Zone::Graveyard, Card::Oust, 0),
                THEM.has(Zone::Hand, Card::Plains, 1),
            ]),
    ];
}
