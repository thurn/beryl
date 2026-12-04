// Generated from the card store by `just card header`: notes go below the end marker.
//! Surgical Extraction {B/P}
//! Instant
//!
//! ({B/P} can be paid with either {B} or 2 life.)
//! Choose target card in a graveyard other than a basic land card. Search its owner's graveyard,
//! hand, and library for any number of cards with the same name as that card and exile them. Then
//! that player shuffles.
// End of the generated card header.

use crate::prelude::*;

const THAT_CARD: Objects = target();

const NOT_BASIC_LAND: Filter = Filter::Not(&Filter::All(&[
    Filter::Supertypes(Supertypes::BASIC),
    land(),
]));

pub static CARD: CardDef = Printed::SurgicalExtraction
    .abilities(&[Ability::spell()
        .target(&TargetSpec::graveyard_card(NOT_BASIC_LAND))
        .effect(&search_zones(
            you(),
            &Players::OwnerOf(THAT_CARD),
            &[Zone::Graveyard, Zone::Hand, Zone::Library],
            Filter::SameNameAs(&THAT_CARD),
            Found::Exile,
        ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const EXTRACTION: &str = Card::SurgicalExtraction;

    const VANILLA: &str = Prop::Vanilla;

    /// The opponent has a copy of the same creature in each of their graveyard, hand and library, and
    /// `ME` casts Surgical Extraction on the one in the graveyard, paying {B}.
    const fn extracting(name: &'static str) -> Scenario {
        Scenario::new(name)
            .hand(P0, &[EXTRACTION])
            .battlefield(P0, &[Card::Swamp])
            .graveyard(P1, &[VANILLA])
            .hand(P1, &[VANILLA])
            .library(P1, &[VANILLA, Card::Island])
    }

    pub const SCENARIOS: &[Scenario] = &[
        extracting("Surgical Extraction exiles the cards in all three zones").actions(&[
            ME.casts(EXTRACTION),
            ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
            Resolve,
            ME.picks_up_to(VANILLA),
            ME.picks_up_to(VANILLA),
            ME.picks_up_to(VANILLA),
            THEM.has(Zone::Exile, VANILLA, 3),
            THEM.has(Zone::Graveyard, VANILLA, 0),
            THEM.has(Zone::Hand, VANILLA, 0),
            THEM.has(Zone::Library, VANILLA, 0),
        ]),
        extracting("Surgical Extraction may leave all of the cards, the target too").actions(&[
            ME.casts(EXTRACTION),
            ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
            Resolve,
            ME.done_picking(),
            THEM.has(Zone::Exile, VANILLA, 0),
            THEM.has(Zone::Graveyard, VANILLA, 1),
            THEM.has(Zone::Hand, VANILLA, 1),
            THEM.has(Zone::Library, VANILLA, 1),
        ]),
        // Snapcaster Mage gives flashback with the card's mana cost, {B/P}, and a Phyrexian
        // symbol of a flashback cost can be paid with life.
        Scenario::new("Surgical Extraction flashed back by Snapcaster Mage paid with life")
            .interaction(&[Card::SnapcasterMage])
            .battlefield(P0, &[Card::Island, Card::Island, Card::Swamp])
            .hand(P0, &[Card::SnapcasterMage])
            .graveyard(P0, &[EXTRACTION])
            .graveyard(P1, &[VANILLA])
            .hand(P1, &[VANILLA])
            .actions(&[
                ME.casts(Card::SnapcasterMage),
                ME.tapped(Card::Island, 2),
                Resolve,
                Resolve,
                ME.casts(EXTRACTION),
                // The Swamp could pay the symbol; the player chooses 2 life instead.
                ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
                ME.tapped(Card::Swamp, 0),
                Resolve,
                ME.picks_up_to(VANILLA),
                ME.picks_up_to(VANILLA),
                ME.life(18),
                THEM.has(Zone::Exile, VANILLA, 2),
                ME.has(Zone::Exile, EXTRACTION, 1),
            ]),
        // The target is gone when the spell resolves, so it is countered on resolution and
        // searches nothing.
        extracting("Surgical Extraction does nothing when Tormod's Crypt exiles its target")
            .interaction(&[Card::TormodsCrypt])
            .battlefield(P1, &[Card::TormodsCrypt])
            .actions(&[
                ME.casts(EXTRACTION),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                THEM.activates(Card::TormodsCrypt, 0),
                THEM.targets_player(THEM),
                Resolve,
                THEM.has(Zone::Exile, VANILLA, 1),
                THEM.has(Zone::Hand, VANILLA, 1),
                THEM.has(Zone::Library, VANILLA, 1),
            ]),
    ];
}
