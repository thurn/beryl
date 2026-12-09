// Generated from the card store by `just card header`: notes go below the end marker.
//! Boros Reckoner {R/W}{R/W}{R/W}
//! Creature — Minotaur Wizard, 3/3
//!
//! Whenever this creature is dealt damage, it deals that much damage to any target.
//! {R/W}: This creature gains first strike until end of turn.
// End of the generated card header.

use crate::prelude::*;
use vellum_card::SpecIx;

pub static CARD: CardDef = Printed::BorosReckoner
    .abilities(&[
        Ability::triggered(&Trigger::IS_DEALT_DAMAGE)
            .target(&TargetSpec::any_target())
            .effect(&Effect::DealDamage {
                to: Recipients::target(SpecIx::new(0)),
                amount: Amount::Carried,
            }),
        Ability::activated(Cost::mana(mana("{R/W}"))).effect(&modify(
            this(),
            &[Modification::AddKeywords(Keywords::FIRST_STRIKE)],
            Duration::EndOfTurn,
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const RECKONER: &str = Card::BorosReckoner;

    pub const SCENARIOS: &[Scenario] = &[
        // Both blockers deal their damage at once, so it triggers once, for the total, and
        // deals that damage after it died.
        Scenario::new("Boros Reckoner blocked by two creatures triggers once after it dies")
            .battlefield(P0, &[RECKONER])
            .battlefield(P1, &[Prop::Vanilla, Prop::GreenCreature])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(RECKONER),
                THEM.chooses(DecisionKind::Blocker, Prop::Vanilla),
                THEM.chooses(DecisionKind::Blocker, Prop::GreenCreature),
                ME.chooses(DecisionKind::DamageDivision, Prop::Vanilla),
                ME.chooses(DecisionKind::DamageDivision, Prop::GreenCreature),
                ME.targets_player(THEM),
                ME.has(Zone::Graveyard, RECKONER, 1),
                stack(1),
                Resolve,
                THEM.life(16),
            ]),
        Scenario::new("Lightning Bolt on Boros Reckoner deals 3 damage to the opponent")
            .interaction(&[Card::LightningBolt])
            .battlefield(P0, &[RECKONER])
            .hand(P1, &[Card::LightningBolt])
            .battlefield(P1, &[Card::Mountain])
            .actions(&[
                THEM.casts(Card::LightningBolt),
                THEM.targets(RECKONER),
                Resolve,
                ME.targets_player(THEM),
                Resolve,
                THEM.life(17),
                ME.has(Zone::Graveyard, RECKONER, 1),
            ]),
        // The first-strike step and the regular step deal damage apart, so each triggers.
        Scenario::new("Boros Reckoner with first strike triggers in both combat damage steps")
            .interaction(&[Card::YouthfulKnight])
            .battlefield(P0, &[RECKONER, Card::Mountain])
            .battlefield(P1, &[Card::YouthfulKnight, Prop::GreenWhiteCreature])
            .actions(&[
                ME.activates(RECKONER, 1),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(RECKONER),
                THEM.chooses(DecisionKind::Blocker, Card::YouthfulKnight),
                THEM.chooses(DecisionKind::Blocker, Prop::GreenWhiteCreature),
                ME.chooses(DecisionKind::DamageDivision, Card::YouthfulKnight),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(18),
                THEM.has(Zone::Graveyard, Card::YouthfulKnight, 1),
                ME.passes(),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(15),
                ME.has(Zone::Graveyard, RECKONER, 1),
            ]),
        // First strike ends with the turn, so on the opponent's turn the attacker's damage
        // reaches it.
        Scenario::new("Boros Reckoner's first strike ends at end of turn")
            .battlefield(P0, &[RECKONER, Card::Mountain])
            .battlefield(P1, &[Prop::Vanilla])
            .library(P0, &[Card::Island; 3])
            .library(P1, &[Card::Island; 3])
            .actions(&[
                ME.activates(RECKONER, 1),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.passes(),
                THEM.attacks_with(Prop::Vanilla),
                ME.chooses(DecisionKind::Blocker, RECKONER),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(18),
                THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
            ]),
    ];
}
