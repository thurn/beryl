//! Flanking ([CR 702.25](https://yawgatog.com/resources/magic-rules/#R70225)), on Benalish
//! Cavalry, complete from the card store with `Keywords::FLANKING` and `Ability::flanking()`.

use vellum_engine::{DecisionKind, TurnStep, Zone};
use vellum_scenario::{Action, P0, P1, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM, advance_to, stack};

use crate::names;

/// A 2/2 with flanking.
pub const CAVALRY: &str = names::BENALISH_CAVALRY;
/// A 2/2 without flanking.
const BEARS: &str = names::BALDUVIAN_BEARS;
/// A 2/4 without flanking, which survives the Cavalry's damage after flanking shrinks it.
const SPIDER: &str = names::GIANT_SPIDER;

/// Benalish Cavalry attacks and Balduvian Bears block it: flanking makes the Bears a 1/1, so
/// they die to 2 damage and the Cavalry survives the 1 they deal. Blocked by another Benalish
/// Cavalry, which has flanking, nothing triggers, and the two 2/2s kill each other. A Giant
/// Spider that survives the block is a 2/4 again on the next turn: the -1/-1 lasts until end
/// of turn.
pub const SCENARIOS: &[Scenario] = &[
    Scenario::new("Flanking gives a blocker without flanking -1/-1")
        .battlefield(P0, &[CAVALRY])
        .battlefield(P1, &[BEARS])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(CAVALRY),
            Action::choose(P1, DecisionKind::Blocker, BEARS),
            advance_to(1, TurnStep::DeclareBlockers),
            stack(1),
            Resolve,
            THEM.pt(BEARS, 1, 1),
            advance_to(1, TurnStep::EndOfCombat),
            THEM.has(Zone::Graveyard, BEARS, 1),
            ME.has(Zone::Battlefield, CAVALRY, 1),
            THEM.life(20),
        ]),
    Scenario::new("Flanking does not trigger on a blocker with flanking")
        .battlefield(P0, &[CAVALRY])
        .battlefield(P1, &[CAVALRY])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(CAVALRY),
            Action::choose(P1, DecisionKind::Blocker, CAVALRY),
            advance_to(1, TurnStep::DeclareBlockers),
            stack(0),
            advance_to(1, TurnStep::EndOfCombat),
            ME.has(Zone::Graveyard, CAVALRY, 1),
            THEM.has(Zone::Graveyard, CAVALRY, 1),
        ]),
    Scenario::new("Flanking's -1/-1 ends with the turn")
        .battlefield(P0, &[CAVALRY])
        .battlefield(P1, &[SPIDER])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(CAVALRY),
            Action::choose(P1, DecisionKind::Blocker, SPIDER),
            advance_to(1, TurnStep::DeclareBlockers),
            stack(1),
            Resolve,
            THEM.pt(SPIDER, 1, 3),
            advance_to(2, TurnStep::Upkeep),
            THEM.has(Zone::Battlefield, SPIDER, 1),
            THEM.pt(SPIDER, 2, 4),
        ]),
];
