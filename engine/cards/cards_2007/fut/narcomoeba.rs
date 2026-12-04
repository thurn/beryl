// Generated from the card store by `just card header`: notes go below the end marker.
//! Narcomoeba {1}{U}
//! Creature — Illusion, 1/1
//!
//! Flying
//! When this card is put into your graveyard from your library, you may put it onto the
//! battlefield.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Narcomoeba
    .keywords(Keywords::FLYING)
    .abilities(&[Ability::triggered(&Trigger::put_into_graveyard(
        Players::You,
        Some(Zone::Library),
    ))
    .in_graveyard()
    .effect(&may(you(), &return_to_battlefield(this())))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const MOEBA: &str = Card::Narcomoeba;
    const SPY: &str = Card::BalustradeSpy;

    /// P0 casts Balustrade Spy on P1, whose library is `library`.
    const fn spy(name: &'static str, library: &'static [&'static str]) -> Scenario {
        Scenario::new(name)
            .interaction(&[SPY])
            .battlefield(P0, &[Card::Swamp, Card::Swamp, Card::Swamp, Card::Swamp])
            .hand(P0, &[SPY])
            .library(P1, library)
    }

    const REVEALED: &[&str] = &[Prop::Vanilla, MOEBA, Card::Plains, Card::Island];

    pub const SCENARIOS: &[Scenario] = &[
        spy(
            "Narcomoeba revealed by Balustrade Spy may enter the battlefield",
            REVEALED,
        )
        .actions(&[
            ME.casts(SPY),
            Resolve,
            ME.targets_player(THEM),
            Resolve,
            Resolve,
            THEM.yes(),
            THEM.controls(MOEBA, 1),
            THEM.has(Zone::Graveyard, MOEBA, 0),
            THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
            THEM.has(Zone::Graveyard, Card::Plains, 1),
        ]),
        spy(
            "Narcomoeba stays in the graveyard when its owner declines",
            REVEALED,
        )
        .actions(&[
            ME.casts(SPY),
            Resolve,
            ME.targets_player(THEM),
            Resolve,
            Resolve,
            THEM.no(),
            THEM.controls(MOEBA, 0),
            THEM.has(Zone::Graveyard, MOEBA, 1),
        ]),
        spy(
            "Narcomoeba already in the graveyard ignores other cards put there from a library",
            &[Prop::Vanilla, Card::Plains],
        )
        .graveyard(P1, &[MOEBA])
        .actions(&[
            ME.casts(SPY),
            Resolve,
            ME.targets_player(THEM),
            Resolve,
            THEM.controls(MOEBA, 0),
            THEM.has(Zone::Graveyard, MOEBA, 1),
        ]),
        Scenario::new("Narcomoeba discarded from the hand stays in the graveyard")
            .interaction(&[Card::Thoughtseize])
            .battlefield(P0, &[Card::Swamp])
            .hand(P0, &[Card::Thoughtseize])
            .hand(P1, &[MOEBA])
            .actions(&[
                ME.casts(Card::Thoughtseize),
                ME.targets_player(THEM),
                Resolve,
                THEM.controls(MOEBA, 0),
                THEM.has(Zone::Graveyard, MOEBA, 1),
            ]),
        // The ability is on the stack when the Narcomoeba is exiled from the graveyard, so
        // there is nothing for it to put onto the battlefield.
        spy(
            "Narcomoeba exiled from the graveyard before its ability resolves stays exiled",
            REVEALED,
        )
        .interaction(&[SPY, Card::TormodsCrypt])
        .battlefield(P1, &[Card::TormodsCrypt])
        .actions(&[
            ME.casts(SPY),
            Resolve,
            ME.targets_player(THEM),
            Resolve,
            ME.passes(),
            THEM.activates(Card::TormodsCrypt, 0),
            THEM.targets_player(THEM),
            Resolve,
            Resolve,
            THEM.controls(MOEBA, 0),
            THEM.has(Zone::Exile, MOEBA, 1),
        ]),
        // The dredge replaces the draw by milling three cards, and a Narcomoeba among them
        // was put into its owner's graveyard from the library.
        Scenario::new("Narcomoeba milled by a dredge triggers")
            .interaction(&[Card::LifeFromTheLoam])
            .at(3, P0, TurnStep::Upkeep)
            .battlefield(P0, &[Card::Swamp])
            .graveyard(P0, &[Card::LifeFromTheLoam])
            .library(P0, &[MOEBA, Card::Plains, Card::Island, Card::Counterspell])
            .actions(&[
                ME.picks_up_to(Card::LifeFromTheLoam),
                Resolve,
                ME.yes(),
                ME.controls(MOEBA, 1),
                ME.has(Zone::Hand, Card::LifeFromTheLoam, 1),
                ME.has(Zone::Graveyard, Card::Plains, 1),
            ]),
    ];
}
