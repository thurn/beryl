// Generated from the card store by `just card header`: notes go below the end marker.
//! Hypnotic Specter {1}{B}{B}
//! Creature — Specter, 2/2
//!
//! Flying
//! Whenever this creature deals damage to an opponent, that player discards a card at random.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::HypnoticSpecter
    .keywords(Keywords::FLYING)
    .abilities(&[Ability::triggered(&Trigger::DEALS_DAMAGE_TO_AN_OPPONENT)
        .effect(&discard_at_random(that_player(), Amount::Fixed(1)))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SPECTER: &str = Card::HypnoticSpecter;

    pub const SCENARIOS: &[Scenario] = &[
        // Its damage to its own controller is no damage to an opponent, and another
        // creature's damage to the opponent is not its damage.
        Scenario::new("Hypnotic Specter ignores damage to you and other creatures' damage")
            .interaction(&[Card::PsionicGift])
            .battlefield(P0, &[SPECTER, Prop::Vanilla, Card::Island, Card::Island])
            .hand(P0, &[Card::PsionicGift, Card::Swamp])
            .hand(P1, &[Card::Island])
            .actions(&[
                ME.casts(Card::PsionicGift),
                ME.targets(SPECTER),
                Resolve,
                Action::activate_granted(P0, SPECTER, 0),
                ME.targets_player(ME),
                Resolve,
                ME.life(19),
                ME.has(Zone::Hand, Card::Swamp, 1),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                THEM.life(18),
                THEM.has(Zone::Hand, Card::Island, 1),
            ]),
        // Ruling: prevented damage is no damage dealt, so the ability doesn't trigger.
        Scenario::new("Hypnotic Specter's prevented damage makes no one discard")
            .interaction(&[Card::MazeOfIth])
            .at(1, P0, TurnStep::BeginningOfCombat)
            .battlefield(P0, &[SPECTER])
            .battlefield(P1, &[Card::MazeOfIth])
            .hand(P1, &[Card::Island])
            .actions(&[
                ME.attacks_with(SPECTER),
                THEM.activates(Card::MazeOfIth, 0),
                ME.tapped(SPECTER, 0),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(20),
                THEM.has(Zone::Hand, Card::Island, 1),
            ]),
    ];
}
