// Generated from the card store by `just card header`: notes go below the end marker.
//! Lure {1}{G}{G}
//! Enchantment — Aura
//!
//! Enchant creature
//! All creatures able to block enchanted creature do so.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Lure
    .abilities(&[
        Ability::spell().target(&TargetSpec::creature()),
        Ability::rule_change(&RuleChange {
            players: Players::You,
            what: Governed::MustBlock(Objects::AttachedTo),
            when: When::AsUsual,
        }),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 702.16h prevents white creatures from blocking a creature with
        // protection from white, so CR 509.1c does not require that block.
        Scenario::new("protection from white frees a white blocker from Lure")
            .interaction(&[Card::MotherOfRunes])
            .hand(P0, &[Card::Lure])
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::MotherOfRunes,
                    Prop::Vanilla,
                    Prop::GreenCreature,
                ],
            )
            .battlefield(P1, &[Prop::Flier])
            .actions(&[
                ME.casts(Card::Lure),
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.activates(Card::MotherOfRunes, 0),
                ME.targets(Prop::Vanilla),
                ME.chooses_color(Colors::WHITE),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                ME.attacks_with(Prop::GreenCreature),
                THEM.chooses(DecisionKind::Blocker, Prop::Flier),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(18),
            ]),
        // CR 509.1c requires Palace Guard to block the Lured creature; CR 509.1a
        // permits it to block another attacker because its ability says so.
        Scenario::new("Palace Guard blocks a Lured attacker and another attacker")
            .interaction(&[Card::PalaceGuard])
            .hand(P0, &[Card::Lure])
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Prop::Vanilla,
                    Prop::GreenCreature,
                ],
            )
            .battlefield(P1, &[Card::PalaceGuard])
            .actions(&[
                ME.casts(Card::Lure),
                ME.targets(Prop::Vanilla),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                ME.attacks_with(Prop::GreenCreature),
                THEM.chooses(DecisionKind::BlockTarget, Prop::Vanilla),
                THEM.chooses(DecisionKind::Blocker, Card::PalaceGuard),
                THEM.chooses(DecisionKind::DamageDivision, Prop::Vanilla),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(20),
            ]),
        // CR 509.1c requires both blockers to obey Lure. Menace does not require
        // any creature to block the other attacker (CR 702.111b).
        Scenario::new("Lure leaves Alley Strangler unblocked")
            .interaction(&[Card::AlleyStrangler])
            .hand(P0, &[Card::Lure])
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Prop::Vanilla,
                    Card::AlleyStrangler,
                ],
            )
            .battlefield(P1, &[Prop::Vanilla, Prop::Flier])
            .actions(&[
                ME.casts(Card::Lure),
                ME.targets(Prop::Vanilla),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                ME.attacks_with(Card::AlleyStrangler),
                THEM.chooses(DecisionKind::Blocker, Prop::Vanilla),
                ME.chooses(DecisionKind::DamageDivision, Prop::Vanilla),
                ME.answers(DecisionKind::DamageDivision, Pick::Done),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(18),
            ]),
        // CR 509.1c requires the maximum number of blocking requirements that can be
        // satisfied without violating a restriction to be obeyed.
        Scenario::new("Silent Arbiter leaves the blocker able to block a Lured flier")
            .interaction(&[Card::SilentArbiter])
            .hand(P0, &[Card::Lure])
            .battlefield(P0, &[Card::Forest, Card::Forest, Card::Forest, Prop::Flier])
            .battlefield(P1, &[Card::SilentArbiter, Prop::Vanilla, Prop::Flier])
            .actions(&[
                ME.casts(Card::Lure),
                ME.targets(Prop::Flier),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Flier),
                advance_to(1, TurnStep::EndOfCombat),
                ME.has(Zone::Graveyard, Prop::Flier, 1),
                THEM.has(Zone::Graveyard, Prop::Flier, 1),
                THEM.life(20),
            ]),
    ];
}
