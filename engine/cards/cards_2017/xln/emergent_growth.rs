// Generated from the card store by `just card header`: notes go below the end marker.
//! Emergent Growth {3}{G}
//! Sorcery
//!
//! Target creature gets +5/+5 until end of turn and must be blocked this turn if able.
// End of the generated card header.

use crate::prelude::*;

static MUST_BE_BLOCKED: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::MustBeBlocked(target()),
    when: When::AsUsual,
};

pub static CARD: CardDef = Printed::EmergentGrowth
    .abilities(&[Ability::spell()
        .target(&TargetSpec::creature())
        .effect(&sequence(&[
            modify(
                target(),
                &[Modification::ModifyPt(5, 5)],
                Duration::EndOfTurn,
            ),
            change_rule(&MUST_BE_BLOCKED, Duration::EndOfTurn),
        ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 509.1c maximizes the number of requirements obeyed: one blocker
        // can satisfy either Lure or Emergent Growth, but cannot satisfy both.
        Scenario::new("a blocker chooses between Emergent Growth and Lure")
            .interaction(&[Card::Lure])
            .at(1, P0, TurnStep::PrecombatMain)
            .hand(P0, &[Card::EmergentGrowth, Card::Lure])
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Prop::Vanilla,
                    Prop::GreenCreature,
                ],
            )
            .battlefield(P1, &[Prop::Flier])
            .actions(&[
                ME.casts(Card::EmergentGrowth),
                ME.targets(Prop::GreenCreature),
                Resolve,
                ME.casts(Card::Lure),
                ME.targets(Prop::Vanilla),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                ME.attacks_with(Prop::GreenCreature),
                THEM.deciding(DecisionKind::BlockTarget, 2),
                THEM.chooses(DecisionKind::BlockTarget, Prop::Vanilla),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(13),
            ]),
        // CR 509.1c requires a block when possible, but a second creature may
        // also block after the requirement has been satisfied.
        Scenario::new("Emergent Growth permits additional blockers")
            .at(1, P0, TurnStep::PrecombatMain)
            .hand(P0, &[Card::EmergentGrowth])
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Prop::Vanilla,
                ],
            )
            .battlefield(P1, &[Prop::Vanilla, Prop::GreenCreature])
            .actions(&[
                ME.casts(Card::EmergentGrowth),
                ME.targets(Prop::Vanilla),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                THEM.chooses(DecisionKind::Blocker, Prop::Vanilla),
                THEM.deciding(DecisionKind::Blocker, 2),
                THEM.chooses(DecisionKind::Blocker, Prop::GreenCreature),
                ME.chooses(DecisionKind::DamageDivision, Prop::Vanilla),
                ME.chooses(DecisionKind::DamageDivision, Prop::GreenCreature),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(20),
            ]),
        // CR 509.1b forbids one blocker for menace; CR 509.1c requires as many
        // blocking requirements as possible to be obeyed.
        Scenario::new("Emergent Growth requires two blockers for menace")
            .interaction(&[Card::AlleyStrangler])
            .at(1, P0, TurnStep::PrecombatMain)
            .hand(P0, &[Card::EmergentGrowth])
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::AlleyStrangler,
                ],
            )
            .permanents(
                P1,
                &[
                    Permanent::new(Prop::Vanilla).counters(CounterKind::PlusOne, 7),
                    Permanent::new(Prop::GreenCreature).counters(CounterKind::PlusOne, 7),
                ],
            )
            .actions(&[
                ME.casts(Card::EmergentGrowth),
                ME.targets(Card::AlleyStrangler),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::AlleyStrangler),
                THEM.chooses(DecisionKind::Blocker, Prop::Vanilla),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.controls(Prop::Vanilla, 1),
                THEM.controls(Prop::GreenCreature, 1),
                THEM.life(20),
            ]),
        // CR 509.1b makes a single blocking creature an illegal declaration.
        Scenario::new("Emergent Growth cannot force one blocker against menace")
            .interaction(&[Card::AlleyStrangler])
            .at(1, P0, TurnStep::PrecombatMain)
            .hand(P0, &[Card::EmergentGrowth])
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::AlleyStrangler,
                ],
            )
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ME.casts(Card::EmergentGrowth),
                ME.targets(Card::AlleyStrangler),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::AlleyStrangler),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(13),
            ]),
        Scenario::new("Emergent Growth forces a block and its +5/+5 ends with the turn")
            .at(1, P0, TurnStep::PrecombatMain)
            .hand(P0, &[Card::EmergentGrowth])
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Prop::Vanilla,
                ],
            )
            .battlefield(P1, &[Prop::Vanilla])
            .library(P0, &[Card::Forest, Card::Forest])
            .library(P1, &[Card::Forest, Card::Forest])
            .actions(&[
                ME.casts(Card::EmergentGrowth),
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.pt(Prop::Vanilla, 7, 6),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
                THEM.life(20),
                advance_to(2, TurnStep::PrecombatMain),
                ME.pt(Prop::Vanilla, 2, 1),
                advance_to(3, TurnStep::PrecombatMain),
                ME.pt(Prop::Vanilla, 2, 1),
            ]),
    ];
}
