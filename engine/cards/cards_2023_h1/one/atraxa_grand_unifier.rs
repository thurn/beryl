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

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Atraxa reveals cards with overlapping types")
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
            ]),
        Scenario::new(
            "Atraxa revealing an artifact creature, a creature and an artifact takes at most two",
        )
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
            &[Prop::Vanilla, Card::GoldMyr, Prop::Artifact, Card::Tundra],
        )
        .actions(&[
            ME.casts(Card::AtraxaGrandUnifier),
            Resolve,
            Resolve,
            ME.picks_up_to(Prop::Vanilla),
            ME.picks_up_to(Card::GoldMyr),
            ME.done_picking(),
            ME.has(Zone::Hand, Prop::Vanilla, 1),
            ME.has(Zone::Hand, Card::GoldMyr, 1),
            ME.has(Zone::Hand, Prop::Artifact, 0),
            ME.has_cards(Zone::Library, 2),
        ]),
        Scenario::new(
            "Atraxa blocked by a first striker with enough power deals no deathtouch damage",
        )
        .interaction(&[Card::WorldgorgerDragon, Card::CoordinatedAssault])
        .battlefield(P0, &[Card::AtraxaGrandUnifier])
        .battlefield(P1, &[Card::WorldgorgerDragon, Card::Mountain])
        .hand(P1, &[Card::CoordinatedAssault])
        .library(P0, &[Card::Island])
        .library(P1, &[Card::Island])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            THEM.passes(),
            ME.attacks_with(Card::AtraxaGrandUnifier),
            THEM.casts(Card::CoordinatedAssault),
            THEM.target_count(1),
            THEM.targets(Card::WorldgorgerDragon),
            THEM.chooses(DecisionKind::Blocker, Card::WorldgorgerDragon),
            advance_to(1, TurnStep::EndOfCombat),
            ME.has(Zone::Graveyard, Card::AtraxaGrandUnifier, 1),
            THEM.controls(Card::WorldgorgerDragon, 1),
            ME.life(20),
        ]),
        Scenario::new("Atraxa deals deathtouch damage to an indestructible creature")
            .interaction(&[Card::DarksteelMyr])
            .battlefield(P0, &[Card::DarksteelMyr])
            .battlefield(P1, &[Card::AtraxaGrandUnifier])
            .library(P0, &[Card::Island])
            .library(P1, &[Card::Island])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::DarksteelMyr),
                THEM.chooses(DecisionKind::Blocker, Card::AtraxaGrandUnifier),
                advance_to(1, TurnStep::EndOfCombat),
                ME.controls(Card::DarksteelMyr, 1),
                THEM.controls(Card::AtraxaGrandUnifier, 1),
                THEM.life(27),
            ]),
    ];
}
