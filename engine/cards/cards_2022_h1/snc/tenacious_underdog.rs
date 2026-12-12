// Generated from the card store by `just card header`: notes go below the end marker.
//! Tenacious Underdog {1}{B}
//! Creature — Human Warrior, 3/2
//!
//! Blitz—{2}{B}{B}, Pay 2 life. (If you cast this spell for its blitz cost, it gains haste and
//! "When this creature dies, draw a card." Sacrifice it at the beginning of the next end step.)
//! You may cast this card from your graveyard using its blitz ability.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::TenaciousUnderdog
    .casting(&[CastingOption::Blitz {
        cost: mana("{2}{B}{B}"),
        parts: &[CostPart::Life(2)],
    }])
    .abilities(&[
        Ability::blitz(),
        Ability::BLITZ_DRAW,
        Ability::cast_self_using(Zone::Graveyard, OptionKind::Blitz),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const UNDERDOG: &str = Card::TenaciousUnderdog;

    /// P0 casts Tenacious Underdog for its blitz cost.
    const BLITZED: Action = Action::Cast {
        player: P0,
        card: UNDERDOG,
        face: FaceIx::FRONT,
        costs: Castings::only(0),
    };

    pub const SCENARIOS: &[Scenario] = &[
        // Blitz (CR 702.152a): haste, sacrificed at the next end step, and it draws a card.
        Scenario::new(
            "blitzed Tenacious Underdog has haste, attacks and is sacrificed drawing a card",
        )
        .battlefield(P0, &[Card::Swamp, Card::Swamp, Card::Swamp, Card::Swamp])
        .hand(P0, &[UNDERDOG])
        .library(P0, &[Card::Island; 3])
        .actions(&[
            BLITZED,
            Resolve,
            ME.life(18),
            ME.creature(UNDERDOG, true),
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(UNDERDOG),
            advance_to(1, TurnStep::End),
            ME.passes(),
            ME.has(Zone::Graveyard, UNDERDOG, 1),
            ME.has_cards(Zone::Hand, 1),
        ]),
        // "You may cast this card from your graveyard using its blitz ability": it costs its
        // blitz cost and 2 life.
        Scenario::new("Tenacious Underdog is cast from the graveyard for its blitz cost")
            .battlefield(P0, &[Card::Swamp, Card::Swamp, Card::Swamp, Card::Swamp])
            .graveyard(P0, &[UNDERDOG])
            .actions(&[BLITZED, Resolve, ME.life(18), ME.controls(UNDERDOG, 1)]),
        // Its mana cost alone does not let it be cast from the graveyard.
        Scenario::new("Tenacious Underdog is not cast from the graveyard for its mana cost")
            .battlefield(P0, &[Card::Swamp, Card::Swamp])
            .graveyard(P0, &[UNDERDOG])
            .hand(P0, &[Card::Swamp])
            .actions(&[
                ME.deciding(DecisionKind::Priority, 2),
                ME.has(Zone::Graveyard, UNDERDOG, 1),
            ]),
        // Cast for its mana cost it has neither haste nor the draw.
        Scenario::new("Tenacious Underdog cast normally draws nothing when it dies")
            .interaction(&[Card::LightningBolt])
            .battlefield(P0, &[Card::Swamp, Card::Swamp])
            .hand(P0, &[UNDERDOG])
            .battlefield(P1, &[Card::Mountain])
            .hand(P1, &[Card::LightningBolt])
            .library(P0, &[Card::Island; 3])
            .actions(&[
                ME.casts(UNDERDOG),
                Resolve,
                ME.creature(UNDERDOG, true),
                ME.life(20),
                ME.passes(),
                THEM.casts(Card::LightningBolt),
                THEM.targets(UNDERDOG),
                ME.has(Zone::Graveyard, UNDERDOG, 1),
                ME.has_cards(Zone::Hand, 0),
            ]),
    ];
}
