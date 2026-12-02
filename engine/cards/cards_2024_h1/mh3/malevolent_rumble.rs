// Generated from the card store by `just card header`: notes go below the end marker.
//! Malevolent Rumble {1}{G}
//! Sorcery
//!
//! Reveal the top four cards of your library. You may put a permanent card from among them into
//! your hand. Put the rest into your graveyard. Create a 0/1 colorless Eldrazi Spawn creature token
//! with "Sacrifice this token: Add {C}."
// End of the generated card header.

use crate::prelude::*;

use crate::tokens::ELDRAZI_SPAWN;

pub static CARD: CardDef = Printed::MalevolentRumble
    .abilities(&[Ability::spell().effect(&sequence(&[
        Effect::Dig {
            player: you(),
            look: Amount::Fixed(4),
            take: Taken::MayTakeRevealed(Filter::Types(Types::PERMANENT)),
            top: 0,
            top_optional: false,
            rest: LibraryRest::Graveyard,
        },
        create_tokens(you(), &ELDRAZI_SPAWN, 1),
    ]))])
    .card()
    .creating(&[&ELDRAZI_SPAWN]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SPAWN: &str = "Eldrazi Spawn Token";

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Malevolent Rumble takes a permanent")
            .hand(P0, &[Card::MalevolentRumble])
            .battlefield(P0, &[Card::Forest, Card::Forest])
            .library(
                P0,
                &[
                    Prop::Instant,
                    Card::Plains,
                    Prop::Vanilla,
                    Prop::Sorcery,
                    Card::Island,
                ],
            )
            .actions(&[
                ME.casts(Card::MalevolentRumble),
                Resolve,
                ME.yes(),
                ME.picks(Card::Plains),
                ME.has(Zone::Hand, Card::Plains, 1),
                ME.token_pt(SPAWN, 0, 1),
                ME.has(Zone::Graveyard, Prop::Instant, 1),
                ME.has(Zone::Graveyard, Prop::Vanilla, 1),
                ME.has(Zone::Graveyard, Prop::Sorcery, 1),
                ME.library_top(&[Card::Island]),
            ]),
        Scenario::new("Malevolent Rumble's Spawn adds one colorless mana immediately")
            .hand(P0, &[Card::MalevolentRumble, Prop::Equipment])
            .battlefield(P0, &[Card::Forest, Card::Forest])
            .library(
                P0,
                &[Prop::Instant, Prop::Sorcery, Prop::Instant, Prop::Sorcery],
            )
            .actions(&[
                ME.casts(Card::MalevolentRumble),
                Resolve,
                ME.token_pt(SPAWN, 0, 1),
                ME.casts(Prop::Equipment),
                Resolve,
                ME.controls(SPAWN, 0),
                ME.controls(Prop::Equipment, 1),
                ME.mana(ManaColor::Colorless, 0),
            ]),
        Scenario::new("A tapped Spawn adds one colorless mana at priority")
            .permanents(P0, &[Permanent::token(SPAWN).sick().tapped()])
            .hand(P0, &[Card::MalevolentRumble, Prop::Equipment])
            .actions(&[
                ME.activates(SPAWN, 0),
                stack(0),
                ME.controls(SPAWN, 0),
                ME.mana(ManaColor::Colorless, 1),
            ]),
        Scenario::new("Malevolent Rumble can decline a permanent")
            .hand(P0, &[Card::MalevolentRumble])
            .battlefield(P0, &[Card::Forest, Card::Forest])
            .library(
                P0,
                &[Card::Plains, Prop::Instant, Prop::Sorcery, Card::Island],
            )
            .actions(&[
                ME.casts(Card::MalevolentRumble),
                Resolve,
                ME.no(),
                ME.token_pt(SPAWN, 0, 1),
                ME.has(Zone::Graveyard, Card::Plains, 1),
                ME.has(Zone::Graveyard, Card::Island, 1),
            ]),
        Scenario::new("Malevolent Rumble with Rest in Peace exiles the rest")
            .interaction(&[Card::RestInPeace])
            .hand(P0, &[Card::MalevolentRumble])
            .battlefield(P0, &[Card::Forest, Card::Forest])
            .battlefield(P1, &[Card::RestInPeace])
            .library(
                P0,
                &[
                    Prop::Instant,
                    Card::Plains,
                    Prop::Vanilla,
                    Prop::Sorcery,
                    Card::Island,
                ],
            )
            .actions(&[
                ME.casts(Card::MalevolentRumble),
                Resolve,
                ME.yes(),
                ME.picks(Card::Plains),
                ME.has(Zone::Hand, Card::Plains, 1),
                ME.token_pt(SPAWN, 0, 1),
                ME.has(Zone::Exile, Prop::Instant, 1),
                ME.has(Zone::Exile, Prop::Vanilla, 1),
                ME.has(Zone::Exile, Prop::Sorcery, 1),
                ME.has(Zone::Graveyard, Prop::Instant, 0),
                ME.library_top(&[Card::Island]),
            ]),
    ];
}
