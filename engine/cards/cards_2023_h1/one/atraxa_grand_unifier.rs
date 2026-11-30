// Generated from the card store by `just card header`: notes go below the end marker.
//! Atraxa, Grand Unifier {3}{G}{W}{U}{B}
//! Legendary Creature — Phyrexian Angel, 7/7
//!
//! Flying, vigilance, deathtouch, lifelink
//! When Atraxa enters, reveal the top ten cards of your library. For each card type, you may put a
//! card of that type from among the revealed cards into your hand. Put the rest on the bottom of
//! your library in a random order. (Artifact, battle, creature, enchantment, instant, land,
//! planeswalker, and sorcery are card types.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::AtraxaGrandUnifier
    .keywords(
        Keywords::DEATHTOUCH
            .union(Keywords::FLYING)
            .union(Keywords::LIFELINK)
            .union(Keywords::VIGILANCE),
    )
    .abilities(&[when_enters(&dig(
        you(),
        10,
        Taken::OneOfEachType,
        LibraryOrder::Random,
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] =
        &[Scenario::new("Atraxa reveals cards with overlapping types")
            .interaction(&[Card::GoldMyr])
            .hand(P0, &[Card::AtraxaGrandUnifier])
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Plains,
                    Card::Island,
                    Card::Swamp,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .library(
                P0,
                &[
                    Prop::Vanilla,
                    Prop::Flier,
                    Card::GoldMyr,
                    Card::Plains,
                    Prop::Instant,
                    Card::Island,
                    Card::Forest,
                    Card::Swamp,
                    Prop::Artifact,
                    Prop::Sorcery,
                    Card::Tundra,
                ],
            )
            .actions(&[
                ME.casts(Card::AtraxaGrandUnifier),
                Resolve,
                Resolve,
                ME.picks_up_to(Prop::Vanilla),
                ME.picks_up_to(Card::GoldMyr),
                ME.picks_up_to(Prop::Sorcery),
                ME.done_picking(),
                ME.has(Zone::Hand, Prop::Vanilla, 1),
                ME.has(Zone::Hand, Card::GoldMyr, 1),
                ME.has(Zone::Hand, Prop::Sorcery, 1),
                ME.has_cards(Zone::Library, 8),
                ME.library_top(&[Card::Tundra]),
            ])];
}
