// Generated from the card store by `just card header`: notes go below the end marker.
//! Green Sun's Zenith {X}{G}
//! Sorcery
//!
//! Search your library for a green creature card with mana value X or less, put it onto the
//! battlefield, then shuffle. Shuffle Green Sun's Zenith into its owner's library.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::GreenSunsZenith
    .abilities(&[Ability::spell().effect(&sequence(&[
        search(
            you(),
            Filter::All(&[
                Filter::Types(Types::CREATURE),
                Filter::Colors(Colors::GREEN),
                Filter::ManaValueAtMostX,
            ]),
            Found::OntoBattlefield,
        ),
        shuffle_into(Players::OwnerOf(this()), this()),
    ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const ZENITH: &str = Card::GreenSunsZenith;

    pub const SCENARIOS: &[Scenario] = &[
        // X is 2, so the green creature of mana value 2 is found and the colorless one is not
        // a choice. The spell then shuffles itself into its owner's library.
        Scenario::new("X two finds a green creature and the spell shuffles into the library")
            .battlefield(P0, &[Card::Forest, Card::Forest, Card::Forest])
            .hand(P0, &[ZENITH])
            .library(
                P0,
                &[Prop::ColorlessCreature, Prop::GreenCreature, Card::Forest],
            )
            .actions(&[
                ME.casts(ZENITH),
                ME.x(2),
                ME.tapped(Card::Forest, 3),
                Resolve,
                ME.picks_up_to(Prop::GreenCreature),
                ME.controls(Prop::GreenCreature, 1),
                ME.has(Zone::Library, ZENITH, 1),
                ME.has(Zone::Graveyard, ZENITH, 0),
                ME.has(Zone::Library, Prop::ColorlessCreature, 1),
            ]),
        // X is 0, so only a creature of mana value 0 qualifies: Dryad Arbor, a green land
        // creature, is found and the Bears of mana value 2 stay in the library.
        Scenario::new("X zero finds Dryad Arbor")
            .interaction(&[Card::DryadArbor])
            .battlefield(P0, &[Card::Forest])
            .hand(P0, &[ZENITH])
            .library(P0, &[Prop::GreenCreature, Card::DryadArbor, Card::Forest])
            .actions(&[
                ME.casts(ZENITH),
                Resolve,
                ME.picks_up_to(Card::DryadArbor),
                ME.controls(Card::DryadArbor, 1),
                ME.creature(Card::DryadArbor, true),
                ME.controls(Prop::GreenCreature, 0),
                ME.has(Zone::Library, ZENITH, 1),
            ]),
        // The opponent's Knowledge Pool lets its owner's opponent cast this card for free. The
        // spell is shuffled into its owner's library, not its caster's.
        Scenario::new(
            "Green Sun's Zenith cast by another player shuffles into its owner's library",
        )
        .interaction(&[Card::KnowledgePool, Card::LightningBolt])
        .permanents(
            P1,
            &[Permanent::new(Card::KnowledgePool).exiled_with(&[ZENITH])],
        )
        .battlefield(P0, &[Card::Mountain])
        .hand(P0, &[Card::LightningBolt])
        .library(P0, &[Prop::GreenCreature, Card::Forest])
        .actions(&[
            ME.casts(Card::LightningBolt),
            ME.targets_player(THEM),
            Resolve,
            ME.chooses(DecisionKind::CastOffer, ZENITH),
            stack(1),
            Resolve,
            ME.has(Zone::Library, ZENITH, 0),
            THEM.has(Zone::Library, ZENITH, 1),
            ME.has(Zone::Graveyard, ZENITH, 0),
        ]),
        // The spell does not resolve, so none of its effects happen: it goes to the
        // graveyard rather than into the library and nothing is found.
        Scenario::new("a countered Green Sun's Zenith goes to the graveyard")
            .interaction(&[Card::Counterspell])
            .battlefield(P0, &[Card::Forest])
            .battlefield(P1, &[Card::Island, Card::Island])
            .hand(P0, &[ZENITH])
            .hand(P1, &[Card::Counterspell])
            .library(P0, &[Prop::GreenCreature, Card::Forest])
            .actions(&[
                ME.casts(ZENITH),
                THEM.casts(Card::Counterspell),
                ME.has(Zone::Graveyard, ZENITH, 1),
                ME.has(Zone::Library, ZENITH, 0),
                ME.controls(Prop::GreenCreature, 0),
            ]),
    ];
}
