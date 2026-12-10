// Generated from the card store by `just card header`: notes go below the end marker.
//! Crabomination {4}{B}{B}
//! Creature — Crab Demon, 5/5
//!
//! Emerge from artifact {5}{B}{B} (You may cast this spell by sacrificing an artifact and paying
//! the emerge cost reduced by that artifact's mana value.)
//! When this creature enters, target opponent exiles the top card of their library, a card at
//! random from their graveyard, and a card at random from their hand. You may cast a spell from
//! among cards exiled this way without paying its mana cost.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Crabomination
    .abilities(&[when_enters(&sequence(&[
        exile_linked(top_of_library(&target_player(), 1)),
        choose_at_random(graveyard_of(&target_player())),
        exile_linked(those()),
        choose_at_random(cards_in(Zone::Hand, &target_player(), Filter::Any)),
        exile_linked(those()),
        may_cast_free(you(), exiled_with_this()),
    ]))
    .target(&TargetSpec::opponent())])
    .casting(&[CastingOption::Emerge {
        cost: mana("{5}{B}{B}"),
        parts: &[CostPart::sacrifice(Filter::Types(Types::ARTIFACT))],
    }])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const CRAB: &str = Card::Crabomination;
    const BOLT: &str = Card::LightningBolt;
    const EMERGE: Action = Action::Cast {
        player: P0,
        card: CRAB,
        face: FaceIx::FRONT,
        costs: Castings::only(0),
    };

    pub const SCENARIOS: &[Scenario] = &[
        // Currency Converter has mana value 1, so the emerge cost {5}{B}{B} costs {4}{B}{B}.
        // Six Swamps pay it and the artifact is sacrificed.
        Scenario::new("Emerge sacrificing Currency Converter costs one less")
            .interaction(&[Card::CurrencyConverter])
            .battlefield(
                P0,
                &[
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::CurrencyConverter,
                ],
            )
            .hand(P0, &[CRAB])
            .actions(&[
                EMERGE,
                ME.has(Zone::Graveyard, Card::CurrencyConverter, 1),
                ME.tapped(Card::Swamp, 6),
                Resolve,
                ME.controls(CRAB, 1),
                Resolve,
                THEM.has(Zone::Exile, Card::Island, 1),
            ]),
        // Mox Diamond has mana value 0, so no reduction: the full {5}{B}{B} is paid, with the
        // Mox's own mana as one of the seven, though it is sacrificed afterwards.
        Scenario::new("Emerge sacrificing Mox Diamond after tapping it for mana")
            .interaction(&[Card::MoxDiamond])
            .battlefield(
                P0,
                &[
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::MoxDiamond,
                ],
            )
            .hand(P0, &[CRAB])
            .actions(&[
                EMERGE,
                ME.has(Zone::Graveyard, Card::MoxDiamond, 1),
                ME.tapped(Card::Swamp, 6),
                Resolve,
                ME.controls(CRAB, 1),
                Resolve,
                THEM.has(Zone::Exile, Card::Island, 1),
            ]),
        Scenario::new("Crabomination exiles three cards and casts one for free")
            .interaction(&[BOLT])
            .battlefield(P0, &[Card::Swamp; 6])
            .hand(P0, &[CRAB])
            .library(P1, &[BOLT, Card::Island])
            .graveyard(P1, &[Card::Forest])
            .hand(P1, &[Prop::Sorcery])
            .actions(&[
                ME.casts(CRAB),
                Resolve,
                Resolve,
                THEM.has(Zone::Exile, BOLT, 1),
                THEM.has(Zone::Exile, Card::Forest, 1),
                THEM.has(Zone::Exile, Prop::Sorcery, 1),
                ME.chooses(DecisionKind::CastOffer, BOLT),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(17),
                THEM.has(Zone::Exile, Card::Forest, 1),
                THEM.has(Zone::Exile, Prop::Sorcery, 1),
            ]),
        Scenario::new("An empty graveyard and hand exile fewer cards")
            .interaction(&[BOLT])
            .battlefield(P0, &[Card::Swamp; 6])
            .hand(P0, &[CRAB])
            .library(P1, &[BOLT, Card::Island])
            .actions(&[
                ME.casts(CRAB),
                Resolve,
                Resolve,
                THEM.has_cards(Zone::Exile, 1),
                ME.chooses(DecisionKind::CastOffer, BOLT),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(17),
            ]),
    ];
}
