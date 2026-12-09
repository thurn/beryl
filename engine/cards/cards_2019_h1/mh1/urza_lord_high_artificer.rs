// Generated from the card store by `just card header`: notes go below the end marker.
//! Urza, Lord High Artificer {2}{U}{U}
//! Legendary Creature — Human Artificer, 1/4
//!
//! When Urza enters, create a 0/0 colorless Construct artifact creature token with "This token gets
//! +1/+1 for each artifact you control."
//! Tap an untapped artifact you control: Add {U}.
//! {5}: Shuffle your library, then exile the top card. Until end of turn, you may play that card
//! without paying its mana cost.
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::CONSTRUCT_ABILITY;
use vellum_card::cost::{Chosen, Measure};

pub static CONSTRUCT: CardDef = Token::ConstructToken.abilities(&[CONSTRUCT_ABILITY]).card();

pub static CARD: CardDef = Printed::UrzaLordHighArtificer
    .abilities(&[
        when_enters(&create_tokens(you(), &CONSTRUCT, 1)),
        Ability::mana(
            Cost::of_parts(&[CostPart::Chosen(
                CostAction::Tap,
                Chosen {
                    zone: Zone::Battlefield,
                    filter: Filter::Types(Types::ARTIFACT),
                    other: false,
                    measure: Measure::Count(1),
                },
            )]),
            ManaSet::one(ManaColor::Blue),
        ),
        Ability::activated(Cost::of(ManaCost::generic(5), &[])).effect(&sequence(&[
            shuffle(you()),
            exile(top_of_library(&you(), 1)),
            permit_cast(
                you(),
                those(),
                Duration::EndOfTurn,
                CastTerms::PLAIN.played().free(),
            ),
        ])),
    ])
    .card()
    .creating(&[&CONSTRUCT]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const URZA: &str = Card::UrzaLordHighArtificer;
    const CONSTRUCT: &str = "Construct Token";

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Urza creates a Construct that counts the artifacts its controller controls")
            .battlefield(P0, &[Card::Island; 4])
            .hand(P0, &[URZA])
            .actions(&[
                ME.casts(URZA),
                Resolve,
                Resolve,
                ME.controls(CONSTRUCT, 1),
                ME.token_pt(CONSTRUCT, 1, 1),
            ]),
        Scenario::new("Urza taps an artifact for blue")
            .battlefield(P0, &[URZA, Prop::Artifact])
            .actions(&[
                ME.activates(URZA, 1),
                ME.tapped(Prop::Artifact, 1),
                ME.tapped(URZA, 0),
                ME.mana(ManaColor::Blue, 1),
            ]),
        Scenario::new("Urza plays the exiled card without paying its mana cost")
            .interaction(&[Card::LightningBolt])
            .battlefield(
                P0,
                &[
                    URZA,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                ],
            )
            .library(P0, &[Card::LightningBolt])
            .library(P1, &[Card::Island, Card::Plains, Card::Swamp, Card::Forest])
            .actions(&[
                ME.activates(URZA, 2),
                Resolve,
                ME.has(Zone::Exile, Card::LightningBolt, 1),
                // Only the player who activated it shuffles.
                THEM.library_top(&[Card::Island, Card::Plains, Card::Swamp, Card::Forest]),
                ME.tapped(Card::Mountain, 5),
                ME.casts(Card::LightningBolt),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(17),
            ]),
        Scenario::new("Urza plays an exiled land")
            .battlefield(
                P0,
                &[
                    URZA,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                ],
            )
            .library(P0, &[Card::Island])
            .actions(&[
                ME.activates(URZA, 2),
                Resolve,
                ME.tapped(Card::Mountain, 5),
                ME.has(Zone::Exile, Card::Island, 1),
                ME.plays(Card::Island),
                ME.controls(Card::Island, 1),
            ]),
        // The Drum has tapped for Urza's ability, so it is tapped and has nothing left for its
        // own: of the two mana the pair could make, only Urza's blue is there.
        Scenario::new("Urza taps a Springleaf Drum for blue and the Drum cannot tap for itself")
            .interaction(&[Card::SpringleafDrum])
            .battlefield(P0, &[URZA, Card::SpringleafDrum])
            .actions(&[
                ME.activates(URZA, 1),
                ME.tapped(Card::SpringleafDrum, 1),
                ME.tapped(URZA, 0),
                ME.mana(ManaColor::Blue, 1),
            ]),
        Scenario::new("Urza leaves an unplayed exiled card in exile")
            .battlefield(
                P0,
                &[
                    URZA,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                ],
            )
            .library(P0, &[Card::Island, Card::Island])
            .library(P1, &[Card::Island; 4])
            .actions(&[
                ME.activates(URZA, 2),
                Resolve,
                ME.has(Zone::Exile, Card::Island, 1),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(3, TurnStep::PrecombatMain),
                ME.has(Zone::Exile, Card::Island, 1),
            ]),
    ];
}
