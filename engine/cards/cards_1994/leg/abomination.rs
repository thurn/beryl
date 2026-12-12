// Generated from the card store by `just card header`: notes go below the end marker.
//! Abomination {3}{B}{B}
//! Creature — Horror, 2/6
//!
//! Whenever this creature blocks or becomes blocked by a green or white creature, destroy that
//! creature at end of combat.
// End of the generated card header.

use crate::prelude::*;

/// A green or white creature: what Abomination's trigger is about.
const GREEN_OR_WHITE_CREATURE: Filter = Filter::All(&[
    Filter::Types(Types::CREATURE),
    Filter::AnyOf(&[Filter::Colors(Colors::GREEN), Filter::Colors(Colors::WHITE)]),
]);

pub static CARD: CardDef = Printed::Abomination
    .abilities(&[
        Ability::triggered(&Trigger::blocks_or_becomes_blocked_by(
            &GREEN_OR_WHITE_CREATURE,
        ))
        .effect(&delay_with(1, Objects::TriggeredOn)),
        Ability::triggered(
            &const { Trigger::step(TurnStep::EndOfCombat, Players::EachPlayer).next() },
        )
        .effect(&destroy(Objects::Carried)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const ABOMINATION: &str = Card::Abomination;
    const SPIDER: &str = Card::GiantSpider;

    pub const SCENARIOS: &[Scenario] = &[
        // Giant Spider is a green 2/4 that survives Abomination's 2 damage, so only the delayed
        // destroy ability can kill it.
        Scenario::new("Abomination blocked by a green creature destroys it at end of combat")
            .interaction(&[SPIDER])
            .battlefield(P0, &[ABOMINATION])
            .battlefield(P1, &[SPIDER])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(ABOMINATION),
                THEM.chooses(DecisionKind::Blocker, SPIDER),
                advance_to(1, TurnStep::DeclareBlockers),
                stack(1),
                Resolve,
                THEM.has(Zone::Battlefield, SPIDER, 1),
                advance_to(1, TurnStep::EndOfCombat),
                stack(1),
                Resolve,
                THEM.has(Zone::Graveyard, SPIDER, 1),
                ME.has(Zone::Battlefield, ABOMINATION, 1),
            ]),
        // A green and white 3/3 is one creature: the trigger is once, not once per color.
        Scenario::new("Abomination blocked by a green and white creature triggers once")
            .battlefield(P0, &[ABOMINATION])
            .battlefield(P1, &[Prop::GreenWhiteCreature])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(ABOMINATION),
                THEM.chooses(DecisionKind::Blocker, Prop::GreenWhiteCreature),
                advance_to(1, TurnStep::DeclareBlockers),
                stack(1),
                Resolve,
                stack(0),
                advance_to(1, TurnStep::EndOfCombat),
                stack(1),
                Resolve,
                THEM.has(Zone::Graveyard, Prop::GreenWhiteCreature, 1),
            ]),
        // Abomination blocking a white attacker: the same trigger, from the blocking side.
        Scenario::new("Abomination blocking a white creature destroys it at end of combat")
            .battlefield(P0, &[Prop::GreenWhiteCreature])
            .battlefield(P1, &[ABOMINATION])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::GreenWhiteCreature),
                THEM.chooses(DecisionKind::Blocker, ABOMINATION),
                advance_to(1, TurnStep::DeclareBlockers),
                stack(1),
                Resolve,
                advance_to(1, TurnStep::EndOfCombat),
                stack(1),
                Resolve,
                ME.has(Zone::Graveyard, Prop::GreenWhiteCreature, 1),
                THEM.has(Zone::Battlefield, ABOMINATION, 1),
            ]),
        // A blue creature is neither green nor white.
        Scenario::new("Abomination blocked by a creature that is neither green nor white")
            .battlefield(P0, &[ABOMINATION])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(ABOMINATION),
                THEM.chooses(DecisionKind::Blocker, Prop::Vanilla),
                advance_to(1, TurnStep::DeclareBlockers),
                stack(0),
                advance_to(1, TurnStep::EndOfCombat),
                stack(0),
            ]),
        // Each green or white blocker is its own trigger and its own delayed destroy.
        Scenario::new("Abomination blocked by two green creatures destroys both at end of combat")
            .interaction(&[SPIDER])
            .battlefield(P0, &[ABOMINATION])
            .battlefield(P1, &[SPIDER, Prop::GreenWhiteCreature])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(ABOMINATION),
                THEM.chooses(DecisionKind::Blocker, SPIDER),
                THEM.chooses(DecisionKind::Blocker, Prop::GreenWhiteCreature),
                ME.answers(
                    DecisionKind::TriggerOrder,
                    Pick::Trigger {
                        card: ABOMINATION,
                        ability: 0,
                    },
                ),
                advance_to(1, TurnStep::DeclareBlockers),
                stack(2),
                Resolve,
                Resolve,
                ME.passes(),
                ME.answers(
                    DecisionKind::TriggerOrder,
                    Pick::Trigger {
                        card: ABOMINATION,
                        ability: 1,
                    },
                ),
                stack(2),
                Resolve,
                Resolve,
                THEM.has(Zone::Graveyard, SPIDER, 1),
                THEM.has(Zone::Graveyard, Prop::GreenWhiteCreature, 1),
            ]),
        // "Destroy" lets the creature regenerate: the shield replaces the destruction.
        Scenario::new("Abomination's destruction can be regenerated")
            .interaction(&[SPIDER])
            .battlefield(P0, &[ABOMINATION])
            .battlefield(P1, &[SPIDER, Card::Plains])
            .hand(P1, &[Prop::Regeneration])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                THEM.passes(),
                ME.attacks_with(ABOMINATION),
                THEM.passes(),
                THEM.chooses(DecisionKind::Blocker, SPIDER),
                advance_to(1, TurnStep::DeclareBlockers),
                stack(1),
                Resolve,
                ME.passes(),
                THEM.casts(Prop::Regeneration),
                THEM.targets(SPIDER),
                advance_to(1, TurnStep::EndOfCombat),
                stack(1),
                Resolve,
                THEM.has(Zone::Battlefield, SPIDER, 1),
                THEM.has(Zone::Graveyard, SPIDER, 0),
            ]),
        // The delayed ability is not Abomination's: removing Abomination after its trigger
        // resolves still destroys the blocked creature at end of combat. Returning it to its
        // owner's hand stands in for a first strike blocker big enough to kill a 2/6.
        Scenario::new("Abomination removed after blocking still destroys the attacker")
            .battlefield(P0, &[SPIDER, Card::Island, Card::Island, Card::Island])
            .hand(P0, &[Prop::Removal])
            .battlefield(P1, &[ABOMINATION])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(SPIDER),
                ME.passes(),
                THEM.chooses(DecisionKind::Blocker, ABOMINATION),
                advance_to(1, TurnStep::DeclareBlockers),
                stack(1),
                Resolve,
                ME.casts(Prop::Removal),
                Resolve,
                THEM.has(Zone::Hand, ABOMINATION, 1),
                advance_to(1, TurnStep::EndOfCombat),
                stack(1),
                Resolve,
                ME.has(Zone::Graveyard, SPIDER, 1),
            ]),
    ];
}
