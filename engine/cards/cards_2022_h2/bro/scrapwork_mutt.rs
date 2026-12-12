// Generated from the card store by `just card header`: notes go below the end marker.
//! Scrapwork Mutt {2}
//! Artifact Creature — Dog, 2/1
//!
//! When this creature enters, you may discard a card. If you do, draw a card.
//! Unearth {1}{R} ({1}{R}: Return this card from your graveyard to the battlefield. It gains haste.
//! Exile it at the beginning of the next end step or if it would leave the battlefield. Unearth
//! only as a sorcery.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ScrapworkMutt
    .abilities(&[
        when_enters(&sequence(&[
            may(you(), &discard(you(), 1)),
            if_then(Condition::Did, &draw(you(), 1)),
        ])),
        Ability::unearth(mana("{1}{R}"), 2),
        Ability::unearth_exile(),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const MUTT: &str = Card::ScrapworkMutt;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new(
            "An unearthed Scrapwork Mutt loots, attacks with haste and is exiled at end of turn",
        )
        .battlefield(P0, &[Card::Mountain, Card::Mountain])
        .graveyard(P0, &[MUTT])
        .hand(P0, &[Prop::Vanilla])
        .library(P0, &[Prop::Sorcery, Card::Island])
        .actions(&[
            ME.activates(MUTT, 1),
            Resolve,
            ME.controls(MUTT, 1),
            Resolve,
            ME.yes(),
            ME.has(Zone::Hand, Prop::Sorcery, 1),
            ME.has(Zone::Graveyard, Prop::Vanilla, 1),
            ME.attacks_with(MUTT),
            advance_to(1, TurnStep::End),
            Resolve,
            ME.has(Zone::Exile, MUTT, 1),
            ME.has(Zone::Graveyard, MUTT, 0),
        ]),
        Scenario::new("An unearthed Scrapwork Mutt that is bounced is exiled")
            .battlefield(P0, &[Card::Mountain, Card::Mountain])
            .battlefield(P1, &[Card::Island, Card::Island, Card::Island])
            .graveyard(P0, &[MUTT])
            .hand(P1, &[Prop::Removal])
            .actions(&[
                ME.activates(MUTT, 1),
                Resolve,
                Resolve,
                ME.passes(),
                THEM.casts(Prop::Removal),
                ME.has(Zone::Exile, MUTT, 1),
                ME.has(Zone::Hand, MUTT, 0),
            ]),
        Scenario::new("An unearthed Scrapwork Mutt that dies is exiled, not put in the graveyard")
            .interaction(&[Card::LightningBolt])
            .battlefield(P0, &[Card::Mountain, Card::Mountain])
            .battlefield(P1, &[Card::Mountain])
            .graveyard(P0, &[MUTT])
            .hand(P1, &[Card::LightningBolt])
            .actions(&[
                ME.activates(MUTT, 1),
                Resolve,
                Resolve,
                ME.passes(),
                THEM.casts(Card::LightningBolt),
                THEM.targets(MUTT),
                ME.has(Zone::Exile, MUTT, 1),
                ME.has(Zone::Graveyard, MUTT, 0),
            ]),
        Scenario::new("Exiling the graveyard in response to unearth leaves the unearth with nothing to return")
        .interaction(&[Card::TormodsCrypt])
        .battlefield(P0, &[Card::Mountain, Card::Mountain])
        .battlefield(P1, &[Card::TormodsCrypt])
        .graveyard(P0, &[MUTT])
        .actions(&[
            ME.activates(MUTT, 1),
            THEM.activates(Card::TormodsCrypt, 0),
            THEM.targets_player(ME),
            Resolve,
            ME.controls(MUTT, 0),
            ME.has(Zone::Exile, MUTT, 1),
        ]),
    Scenario::new("A countered delayed exile leaves an unearthed Scrapwork Mutt on the battlefield")
        .interaction(&[Card::Stifle])
        .battlefield(P0, &[Card::Mountain, Card::Mountain])
        .battlefield(P1, &[Card::Island])
        .graveyard(P0, &[MUTT])
        .hand(P1, &[Card::Stifle])
        .actions(&[
            ME.activates(MUTT, 1),
            Resolve,
            Resolve,
            ME.passes(),
            ME.done_attacking(),
            advance_to(1, TurnStep::End),
            ME.passes(),
            THEM.casts(Card::Stifle),
            ME.controls(MUTT, 1),
            ME.has(Zone::Exile, MUTT, 0),
        ]),
    ];
}
