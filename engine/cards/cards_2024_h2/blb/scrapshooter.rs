// Generated from the card store by `just card header`: notes go below the end marker.
//! Scrapshooter {1}{G}{G}
//! Creature — Raccoon Archer, 4/4
//!
//! Gift a card (You may promise an opponent a gift as you cast this spell. If you do, when it
//! enters, they draw a card.)
//! Reach
//! When this creature enters, if the gift was promised, destroy target artifact or enchantment an
//! opponent controls.
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::GIFT_A_CARD;

pub static CARD: CardDef = Printed::Scrapshooter
    .keywords(Keywords::REACH)
    .abilities(&[
        Ability::gift_enters(&GIFT_A_CARD),
        Ability::triggered(&Trigger::ENTERS)
            .only_if(&Condition::Paid(CastingKind::Gift))
            .target(&TargetSpec::permanent(Filter::All(&[
                Filter::Types(Types::ARTIFACT.union(Types::ENCHANTMENT)),
                Filter::Whose(&Players::EachOpponent),
            ])))
            .effect(&destroy(target())),
    ])
    .casting(&[CastingOption::Gift])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SHOOTER: &str = Card::Scrapshooter;
    const THOPTER: &str = Card::Ornithopter;

    /// Scrapshooter cast with its gift promised.
    const PROMISED: Action = Action::Cast {
        player: P0,
        card: SHOOTER,
        face: FaceIx::FRONT,
        costs: Castings::only(0),
    };

    pub const SCENARIOS: &[Scenario] = &[
        // The destroy lets its target regenerate, and a land entering later triggers neither
        // of Scrapshooter's abilities: only its own entering does.
        Scenario::new("Scrapshooter's destroy can be regenerated and only it entering triggers")
            .hand(P0, &[SHOOTER, Card::Forest])
            .battlefield(P0, &[Card::Forest; 3])
            .battlefield(P1, &[THOPTER, Card::Plains])
            .hand(P1, &[Prop::Regeneration])
            .library(P1, &[Card::Island, Card::Island, Card::Island])
            .actions(&[
                PROMISED,
                // Its only target is the Ornithopter. Nobody can do more than pass after it,
                // so the stack resolves until Scrapshooter's two triggers wait to be ordered.
                THEM.casts(Prop::Regeneration),
                Action::order_trigger(P0, SHOOTER, 1),
                stack(0),
                THEM.has(Zone::Hand, Card::Island, 1),
                THEM.controls(THOPTER, 1),
                THEM.tapped(THOPTER, 1),
                ME.plays(Card::Forest),
                ME.controls(Card::Forest, 4),
                // Nobody has more to do than pass, so the game goes on to the opponent's
                // draw: one Island from the gift and one drawn, none from the land entering.
                THEM.has(Zone::Hand, Card::Island, 2),
            ]),
    ];
}
