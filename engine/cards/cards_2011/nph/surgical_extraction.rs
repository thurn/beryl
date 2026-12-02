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

    const BOLT: &str = Card::LightningBolt;

    /// The opponent has a Lightning Bolt in each of their graveyard, hand and library, and
    /// `ME` casts Surgical Extraction on the one in the graveyard, paying {B}.
    const fn extracting(name: &'static str) -> Scenario {
        Scenario::new(name)
            .hand(P0, &[EXTRACTION])
            .battlefield(P0, &[Card::Swamp])
            .graveyard(P1, &[BOLT])
            .hand(P1, &[BOLT])
            .library(P1, &[BOLT, Card::Island])
    }

    pub const SCENARIOS: &[Scenario] = &[
        extracting("Surgical Extraction exiles the cards in all three zones").actions(&[
            ME.casts(EXTRACTION),
            ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
            Resolve,
            ME.picks_up_to(BOLT),
            ME.picks_up_to(BOLT),
            ME.picks_up_to(BOLT),
            THEM.has(Zone::Exile, BOLT, 3),
            THEM.has(Zone::Graveyard, BOLT, 0),
            THEM.has(Zone::Hand, BOLT, 0),
            THEM.has(Zone::Library, BOLT, 0),
        ]),
        extracting("Surgical Extraction may leave all of the cards, the target too").actions(&[
            ME.casts(EXTRACTION),
            ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
            Resolve,
            ME.done_picking(),
            THEM.has(Zone::Exile, BOLT, 0),
            THEM.has(Zone::Graveyard, BOLT, 1),
            THEM.has(Zone::Hand, BOLT, 1),
            THEM.has(Zone::Library, BOLT, 1),
        ]),
    ];
}
