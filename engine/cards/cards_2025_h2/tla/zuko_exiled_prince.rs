// Generated from the card store by `just card header`: notes go below the end marker.
//! Zuko, Exiled Prince {3}{R}
//! Legendary Creature — Human Noble, 4/3
//!
//! Firebending 3 (Whenever this creature attacks, add {R}{R}{R}. This mana lasts until end of
//! combat.)
//! {3}: Exile the top card of your library. You may play that card this turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ZukoExiledPrince
    .abilities(&[
        firebending(3),
        Ability::activated(Cost::mana(mana("{3}"))).effect(&sequence(&[
            exile(top_of_library(&you(), 1)),
            permit_cast(
                you(),
                those(),
                Duration::EndOfTurn,
                CastTerms::PLAIN.played().worded_this_turn(),
            ),
        ])),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const ZUKO: &str = Card::ZukoExiledPrince;

    /// Firebending's trigger goes on the stack and adds nothing until it resolves. Its {R}{R}{R}
    /// is still in the pool after combat damage, where it pays for Zuko's own ability. The land
    /// that ability exiles can't be played during combat, only in the second main phase.
    const AFTER_DAMAGE: Scenario =
        Scenario::new("firebending mana pays for Zuko's ability after combat damage")
            .battlefield(P0, &[ZUKO])
            .library(P0, &[Card::Forest, Card::Island, Card::Island])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(ZUKO),
                ME.done_attacking(),
                advance_to(1, TurnStep::DeclareAttackers),
                stack(1),
                ME.mana(ManaColor::Red, 0),
                Resolve,
                ME.mana(ManaColor::Red, 3),
                advance_to(1, TurnStep::CombatDamage),
                THEM.life(16),
                ME.mana(ManaColor::Red, 3),
                ME.activates(ZUKO, 1),
                Resolve,
                ME.has(Zone::Exile, Card::Forest, 1),
                ME.mana(ManaColor::Red, 0),
                // Only passing: a land is played only in a main phase.
                ME.deciding(DecisionKind::Priority, 1),
                advance_to(1, TurnStep::PostcombatMain),
                ME.plays(Card::Forest),
                ME.controls(Card::Forest, 1),
            ]);

    /// Unspent, the firebending mana is lost as the combat phase ends, so Zuko's ability can't
    /// be activated in the second main phase.
    const LOST_AFTER_COMBAT: Scenario =
        Scenario::new("firebending mana is lost in the second main phase")
            .battlefield(P0, &[ZUKO])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(ZUKO),
                ME.done_attacking(),
                advance_to(1, TurnStep::DeclareAttackers),
                Resolve,
                advance_to(1, TurnStep::EndOfCombat),
                ME.mana(ManaColor::Red, 3),
                advance_to(1, TurnStep::PostcombatMain),
                ME.mana(ManaColor::Red, 0),
                ME.deciding(DecisionKind::Priority, 1),
            ]);

    pub const SCENARIOS: &[Scenario] = &[AFTER_DAMAGE, LOST_AFTER_COMBAT];
}
