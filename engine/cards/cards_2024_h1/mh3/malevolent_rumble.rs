// Generated from the card store by `just card header`: notes go below the end marker.
//! Malevolent Rumble {1}{G}
//! Sorcery
//!
//! Reveal the top four cards of your library. You may put a permanent card from among them into
//! your hand. Put the rest into your graveyard. Create a 0/1 colorless Eldrazi Spawn creature token
//! with "Sacrifice this token: Add {C}."
// End of the generated card header.

use crate::prelude::*;

// The Spawn instruction is recorded in data/card-escalations.json: its mana ability is unsupported.
pub static CARD: CardDef = Printed::MalevolentRumble
    .abilities(&[Ability::spell().effect(&Effect::Dig {
        player: you(),
        look: Amount::Fixed(4),
        take: Taken::MayTakeRevealed(Filter::Types(Types::PERMANENT)),
        top: 0,
        rest: LibraryRest::Graveyard,
    })])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Malevolent Rumble takes a permanent")
            .hand(P0, &[Card::MalevolentRumble])
            .battlefield(P0, &[Card::Forest, Card::Forest])
            .library(P0, &[Prop::Instant, Card::Plains, Prop::Vanilla, Prop::Sorcery, Card::Island])
            .actions(&[
                ME.casts(Card::MalevolentRumble),
                Resolve,
                ME.yes(),
                ME.picks(Card::Plains),
                ME.has(Zone::Hand, Card::Plains, 1),
                ME.has(Zone::Graveyard, Prop::Instant, 1),
                ME.has(Zone::Graveyard, Prop::Vanilla, 1),
                ME.has(Zone::Graveyard, Prop::Sorcery, 1),
                ME.library_top(&[Card::Island]),
            ]),
        Scenario::new("Malevolent Rumble can decline a permanent")
            .hand(P0, &[Card::MalevolentRumble])
            .battlefield(P0, &[Card::Forest, Card::Forest])
            .library(P0, &[Card::Plains, Prop::Instant, Prop::Sorcery, Card::Island])
            .actions(&[
                ME.casts(Card::MalevolentRumble),
                Resolve,
                ME.no(),
                ME.has(Zone::Graveyard, Card::Plains, 1),
                ME.has(Zone::Graveyard, Card::Island, 1),
            ]),
    ];
}
