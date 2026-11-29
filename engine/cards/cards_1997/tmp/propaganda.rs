// Generated from the card store by `just card header`: notes go below the end marker.
//! Propaganda {2}{U}
//! Enchantment
//!
//! Creatures can't attack you unless their controller pays {2} for each creature they control
//! that's attacking you.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Propaganda
    .abilities(&[Ability::rule_change(&RuleChange {
        players: Players::You,
        what: Governed::AttackCost(ManaCost::generic(2)),
        when: When::AsUsual,
    })])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 613.1f applies ability-removing effects to the objects they specify;
        // Humility removes creature abilities, not Propaganda's enchantment ability.
        Scenario::new("Humility does not remove Propaganda's attack cost")
            .interaction(&[Card::Humility])
            .battlefield(P0, &[Prop::Vanilla, Card::Island, Card::Island])
            .battlefield(P1, &[Card::Propaganda, Card::Humility])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                advance_to(1, TurnStep::DeclareAttackers),
                ME.tapped(Card::Island, 2),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(19),
            ]),
        // CR 508.1f leaves a creature with vigilance untapped when it attacks, so its mana
        // ability remains available to pay the attack cost in CR 508.1h.
        Scenario::new("a vigilant Gold Myr pays for its attack under Propaganda")
            .interaction(&[Card::GoldMyr, Card::Vigilance])
            .hand(P0, &[Card::Vigilance])
            .permanents(
                P0,
                &[
                    Permanent::new(Card::GoldMyr).tapped(),
                    Permanent::new(Card::Plains),
                ],
            )
            .battlefield(P1, &[Card::Propaganda])
            .actions(&[
                ME.casts(Card::Vigilance),
                Resolve,
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::GoldMyr),
                advance_to(3, TurnStep::DeclareAttackers),
                ME.tapped(Card::GoldMyr, 1),
                ME.tapped(Card::Plains, 1),
                advance_to(3, TurnStep::PostcombatMain),
                THEM.life(19),
            ]),
        // CR 508.1d does not require a player to pay a cost to attack.
        Scenario::new("a required attacker may stay home rather than pay Propaganda")
            .interaction(&[Card::BloodrockCyclops])
            .battlefield(P0, &[Card::BloodrockCyclops, Card::Island, Card::Island])
            .battlefield(P1, &[Card::Propaganda])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.deciding(DecisionKind::Attacker, 2),
                ME.done_attacking(),
                advance_to(1, TurnStep::PostcombatMain),
                ME.tapped(Card::Island, 0),
                THEM.life(20),
            ]),
        // CR 508.1h pays attack costs after attackers are declared.
        Scenario::new("a required attacker can pay to attack under Propaganda")
            .interaction(&[Card::BloodrockCyclops])
            .battlefield(P0, &[Card::BloodrockCyclops, Card::Island, Card::Island])
            .battlefield(P1, &[Card::Propaganda])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::BloodrockCyclops),
                advance_to(1, TurnStep::DeclareAttackers),
                ME.tapped(Card::Island, 2),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(17),
            ]),
        // Under Mana Reflection one Island makes {U}{U}, which pays {2} for one attacker. The
        // engine offered Wild Nacatl, but the enumerating reference for combat counted the
        // Island as one mana and called the attack unpayable.
        Scenario::new("under Mana Reflection one Island pays for an attacker")
            .interaction(&[Card::ManaReflection, Card::WildNacatl])
            .battlefield(P0, &[Card::WildNacatl, Card::ManaReflection, Card::Island])
            .battlefield(P1, &[Card::Propaganda])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                // Done and Wild Nacatl.
                ME.deciding(DecisionKind::Attacker, 2),
                ME.attacks_with(Card::WildNacatl),
                advance_to(1, TurnStep::DeclareAttackers),
                ME.tapped(Card::Island, 1),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(19),
            ]),
    ];
}
