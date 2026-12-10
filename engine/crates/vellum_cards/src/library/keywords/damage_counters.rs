//! Infect ([CR 702.90](https://yawgatog.com/resources/magic-rules/#R70290)) and wither
//! ([CR 702.80](https://yawgatog.com/resources/magic-rules/#R70280)), on Glistener Elf and
//! Boggart Ram-Gang, both complete from the card store with `Keywords::INFECT` and
//! `Keywords::WITHER`.

use vellum_engine::state::CounterKind;
use vellum_engine::{DecisionKind, TurnStep, Zone};
use vellum_scenario::{Action, P0, P1, Permanent, Pick, Scenario};
use vellum_scenario_types::{ME, THEM, advance_to};

use crate::names;

/// A 1/1 with infect.
pub const ELF: &str = names::GLISTENER_ELF;
/// A 3/3 with haste and wither.
pub const RAM_GANG: &str = names::BOGGART_RAM_GANG;
/// A 2/2.
const BEARS: &str = names::BALDUVIAN_BEARS;
/// A 6/4.
const WURM: &str = names::CRAW_WURM;

/// Unblocked, Glistener Elf gives the defending player a poison counter and no life is lost
/// ([CR 702.90b](https://yawgatog.com/resources/magic-rules/#R70290b)): "Damage dealt to a
/// player by a source with infect doesn’t cause that player to lose life. Rather, it causes
/// that source’s controller to give the player that many poison counters." Blocked by
/// Balduvian Bears with a +1/+1 counter, it puts a -1/-1 counter on them
/// ([CR 702.90c](https://yawgatog.com/resources/magic-rules/#R70290c)), and the pair of
/// counters is removed at the next check
/// ([CR 704.5q](https://yawgatog.com/resources/magic-rules/#R7045q)): "If a permanent has both
/// a +1/+1 counter and a -1/-1 counter on it, N +1/+1 and N -1/-1 counters are removed from
/// it". The Bears are a 2/2 with no counters, and their 3 damage kills the Elf.
pub const INFECT_SCENARIOS: &[Scenario] = &[
    Scenario::new("Unblocked infect gives a poison counter and no life loss")
        .battlefield(P0, &[ELF])
        .battlefield(P1, &[BEARS])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(ELF),
            THEM.answers(DecisionKind::Blocker, Pick::Done),
            advance_to(1, TurnStep::EndOfCombat),
            THEM.player_counters(CounterKind::Poison, 1),
            THEM.life(20),
        ]),
    Scenario::new("Infect's -1/-1 counter cancels a +1/+1 counter")
        .battlefield(P0, &[ELF])
        .permanents(
            P1,
            &[Permanent::new(BEARS).counters(CounterKind::PlusOne, 1)],
        )
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(ELF),
            Action::choose(P1, DecisionKind::Blocker, BEARS),
            advance_to(1, TurnStep::EndOfCombat),
            THEM.counters(BEARS, CounterKind::PlusOne, 0),
            THEM.counters(BEARS, CounterKind::MinusOne, 0),
            THEM.pt(BEARS, 2, 2),
            ME.has(Zone::Graveyard, ELF, 1),
            THEM.player_counters(CounterKind::Poison, 0),
        ]),
];

/// Blocked by Craw Wurm, Boggart Ram-Gang puts three -1/-1 counters on it
/// ([CR 702.80a](https://yawgatog.com/resources/magic-rules/#R70280a)): "Damage dealt to a
/// creature by a source with wither isn’t marked on that creature. Rather, it causes that
/// source’s controller to put that many -1/-1 counters on that creature." The Wurm is a 3/1
/// with no damage marked, and its 6 damage kills the Ram-Gang. Unblocked, the Ram-Gang deals
/// ordinary damage to a player.
pub const WITHER_SCENARIOS: &[Scenario] = &[
    Scenario::new("Wither puts -1/-1 counters on a blocker")
        .battlefield(P0, &[RAM_GANG])
        .battlefield(P1, &[WURM])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(RAM_GANG),
            Action::choose(P1, DecisionKind::Blocker, WURM),
            advance_to(1, TurnStep::EndOfCombat),
            THEM.counters(WURM, CounterKind::MinusOne, 3),
            THEM.pt(WURM, 3, 1),
            ME.has(Zone::Graveyard, RAM_GANG, 1),
        ]),
    Scenario::new("Wither deals ordinary damage to a player")
        .battlefield(P0, &[RAM_GANG])
        .battlefield(P1, &[WURM])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(RAM_GANG),
            THEM.answers(DecisionKind::Blocker, Pick::Done),
            advance_to(1, TurnStep::EndOfCombat),
            THEM.life(17),
            THEM.player_counters(CounterKind::Poison, 0),
        ]),
];
