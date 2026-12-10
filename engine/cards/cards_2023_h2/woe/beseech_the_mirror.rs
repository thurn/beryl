// Generated from the card store by `just card header`: notes go below the end marker.
//! Beseech the Mirror {1}{B}{B}{B}
//! Sorcery
//!
//! Bargain (You may sacrifice an artifact, enchantment, or token as you cast this spell.)
//! Search your library for a card, exile it face down, then shuffle. If this spell was bargained,
//! you may cast the exiled card without paying its mana cost if that spell's mana value is 4 or
//! less. Put the exiled card into your hand if it wasn't cast this way.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::BeseechTheMirror
    .abilities(&[Ability::spell().effect(&sequence(&[
        search(you(), Filter::Any, Found::ExileFaceDown),
        for_each_object(
            those(),
            &sequence(&[
                if_then(
                    Condition::Paid(CastingKind::Bargain),
                    &Effect::MayCast {
                        player: you(),
                        card: Objects::Each,
                        free: true,
                        free_below: Some(Amount::Fixed(5)),
                        copy: false,
                        face: CastFace::Up,
                        within_x: false,
                    },
                ),
                if_then(
                    Condition::Not(&Condition::Did),
                    &return_to_hand(Objects::Each),
                ),
            ]),
        ),
    ]))])
    .casting(&[CastingOption::Bargain])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const BESEECH: &str = Card::BeseechTheMirror;
    const BOLT: &str = Card::LightningBolt;
    const BARGAINED: Action = Action::Cast {
        player: P0,
        card: BESEECH,
        face: FaceIx::FRONT,
        costs: Castings::only(0),
    };

    pub const SCENARIOS: &[Scenario] = &[
        // Mishra's Bauble is the sacrificed artifact. The found Lightning Bolt is cast free at
        // once, so it is not put into the hand.
        Scenario::new("Bargained Beseech the Mirror casts the found card for free")
            .interaction(&[BOLT, Card::MishrasBauble])
            .battlefield(
                P0,
                &[
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::MishrasBauble,
                ],
            )
            .hand(P0, &[BESEECH])
            .library(P0, &[BOLT, Card::Swamp])
            .actions(&[
                BARGAINED,
                Resolve,
                ME.picks(BOLT),
                ME.chooses(DecisionKind::CastOffer, BOLT),
                ME.targets_player(THEM),
                stack(1),
                Resolve,
                THEM.life(17),
                ME.has(Zone::Hand, BOLT, 0),
                ME.has(Zone::Graveyard, BOLT, 1),
                ME.has(Zone::Graveyard, Card::MishrasBauble, 1),
            ]),
        Scenario::new("Beseech the Mirror that was not bargained puts the card into hand")
            .interaction(&[BOLT])
            .battlefield(P0, &[Card::Swamp; 4])
            .hand(P0, &[BESEECH])
            .library(P0, &[BOLT, Card::Swamp])
            .actions(&[
                ME.casts(BESEECH),
                Resolve,
                ME.picks(BOLT),
                ME.has(Zone::Hand, BOLT, 1),
                ME.has(Zone::Exile, BOLT, 0),
                THEM.life(20),
            ]),
        Scenario::new("A found card of mana value five goes to hand even when bargained")
            .interaction(&[Card::MishrasBauble, Card::DoublingSeason])
            .battlefield(
                P0,
                &[
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::MishrasBauble,
                ],
            )
            .hand(P0, &[BESEECH])
            .library(P0, &[Card::DoublingSeason, Card::Swamp])
            .actions(&[
                BARGAINED,
                Resolve,
                ME.picks(Card::DoublingSeason),
                ME.has(Zone::Hand, Card::DoublingSeason, 1),
            ]),
        Scenario::new("The opponent does not see the face-down card unless it is cast")
            .interaction(&[BOLT])
            .battlefield(P0, &[Card::Swamp; 4])
            .hand(P0, &[BESEECH])
            .library(P0, &[BOLT, Card::Swamp])
            .actions(&[
                ME.casts(BESEECH),
                Resolve,
                ME.picks(BOLT),
                ME.has(Zone::Hand, BOLT, 1),
                THEM.has(Zone::Hand, BOLT, 0),
            ]),
    ];
}
