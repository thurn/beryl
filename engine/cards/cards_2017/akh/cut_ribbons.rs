// Generated from the card store by `just card header`: notes go below the end marker.
//! Cut {1}{R}
//! Sorcery
//!
//! Cut deals 4 damage to target creature.
//!
//! Ribbons {X}{B}{B}
//! Sorcery
//!
//! Aftermath (Cast this spell only from your graveyard. Then exile it.)
//! Each opponent loses X life.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = card_with_shape(
    Card::CutRibbons,
    PrintedShape::Cut,
    &[
        Printed::Cut.abilities(&[Ability::spell()
            .target(&TargetSpec::permanent(creature()))
            .effect(&Effect::DealDamage {
                to: Recipients::Permanents(target()),
                amount: Amount::Fixed(4),
            })]),
        Printed::Ribbons
            .abilities(&[Ability::spell().effect(&Effect::LoseLife {
                player: Players::EachOpponent,
                amount: Amount::X,
            })])
            .casting(&[CastingOption::Aftermath]),
    ],
);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const BOTH: &str = Card::CutRibbons;

    /// Cut from the hand, or Ribbons from the graveyard (aftermath, the second option the
    /// card lists: its first face casts nothing special).
    const RIBBONS: Action = Action::Cast {
        player: P0,
        card: BOTH,
        face: FaceIx::BACK,
        costs: Castings::only(0),
    };

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Cut deals 4 damage, enough to destroy a creature with toughness 4")
            .interaction(&[Card::Six])
            .battlefield(P0, &[Card::Mountain, Card::Mountain])
            .battlefield(P1, &[Card::Six])
            .hand(P0, &[BOTH])
            .actions(&[
                ME.casts(BOTH),
                Resolve,
                THEM.has(Zone::Graveyard, Card::Six, 1),
                ME.has(Zone::Graveyard, BOTH, 1),
            ]),
        Scenario::new("Cut deals only 4 damage, which a creature with toughness 5 survives")
            .interaction(&[Card::EarthElemental])
            .battlefield(P0, &[Card::Mountain, Card::Mountain])
            .battlefield(P1, &[Card::EarthElemental])
            .hand(P0, &[BOTH])
            .actions(&[
                ME.casts(BOTH),
                Resolve,
                THEM.controls(Card::EarthElemental, 1),
                ME.has(Zone::Graveyard, BOTH, 1),
            ]),
        Scenario::new("Ribbons from the graveyard makes each opponent lose X life and is exiled")
            .battlefield(P0, &[Card::Swamp; 5])
            .graveyard(P0, &[BOTH])
            .actions(&[
                RIBBONS,
                ME.x(3),
                Resolve,
                THEM.life(17),
                ME.has(Zone::Exile, BOTH, 1),
            ]),
        Scenario::new("Ribbons cannot be cast from the hand")
            .battlefield(P0, &[Card::Swamp; 5])
            .hand(P0, &[BOTH, Card::Swamp])
            .actions(&[
                // Black mana alone pays for Ribbons but not for Cut, so no cast of the card
                // is offered from the hand: Ribbons can be cast only from a graveyard.
                Action::assert(Assertion::CastAvailable {
                    player: P0,
                    zone: Zone::Hand,
                    card: BOTH,
                    available: false,
                }),
            ]),
        Scenario::new("Ribbons countered from the graveyard is exiled")
            .battlefield(P0, &[Card::Swamp; 5])
            .graveyard(P0, &[BOTH])
            .battlefield(P1, &[Card::Island, Card::Island])
            .hand(P1, &[Card::Counterspell])
            .actions(&[
                RIBBONS,
                ME.x(3),
                THEM.casts(Card::Counterspell),
                ME.has(Zone::Exile, BOTH, 1),
                ME.has(Zone::Graveyard, BOTH, 0),
                THEM.life(20),
            ]),
    ];
}
