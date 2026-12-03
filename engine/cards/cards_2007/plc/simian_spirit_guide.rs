// Generated from the card store by `just card header`: notes go below the end marker.
//! Simian Spirit Guide {2}{R}
//! Creature — Ape Spirit, 2/2
//!
//! Exile this card from your hand: Add {R}.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SimianSpiritGuide
    .abilities(&[Ability::mana(
        Cost::of_parts(&[CostPart::This(CostAction::Exile)]),
        ManaSet::one(ManaColor::Red),
    )
    .in_hand()])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const GUIDE: &str = Card::SimianSpiritGuide;
    const BOLT: &str = Card::LightningBolt;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("exiling it from hand pays the red for a spell")
            .interaction(&[BOLT])
            .hand(P0, &[GUIDE, BOLT])
            .actions(&[
                ME.casts(BOLT),
                ME.targets_player(THEM),
                ME.has(Zone::Exile, GUIDE, 1),
                Resolve,
                THEM.life(17),
            ]),
        Scenario::new("Pithing Needle naming it does not stop its mana ability")
            .interaction(&[BOLT, Card::PithingNeedle])
            .hand(P0, &[GUIDE, BOLT, Card::PithingNeedle])
            .battlefield(P0, &[Card::Mountain])
            .actions(&[
                ME.casts(Card::PithingNeedle),
                Resolve,
                ME.names(GUIDE),
                ME.casts(BOLT),
                ME.targets_player(THEM),
                ME.has(Zone::Exile, GUIDE, 1),
                Resolve,
                THEM.life(17),
            ]),
        // Ninjutsu's cost returns the unblocked attacker, here the Guide itself, and costs
        // {1}{U}{B}. The Guide's {R} could pay the generic mana once it is back in hand, but
        // mana abilities are activated before costs are paid, so with only an Island and a
        // Swamp the ninjutsu ability is not offered and P0 can only pass.
        Scenario::new("returned to hand as a cost it cannot pay for the same activation")
            .interaction(&[Card::KaitoBaneOfNightmares])
            .hand(P0, &[Card::KaitoBaneOfNightmares])
            .battlefield(P0, &[GUIDE, Card::Island, Card::Swamp])
            .battlefield(P1, &[Prop::Flier])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(GUIDE),
                THEM.answers(DecisionKind::Blocker, Pick::Done),
                // P0 is never asked: nothing but passing was possible, and the Guide dealt its own 2.
                THEM.life(18),
                ME.has(Zone::Hand, Card::KaitoBaneOfNightmares, 1),
                ME.controls(GUIDE, 1),
            ]),
    ];
}
