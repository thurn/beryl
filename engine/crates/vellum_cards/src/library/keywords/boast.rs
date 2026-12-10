//! Boast ([CR 702.142](https://yawgatog.com/resources/magic-rules/#R702142)).

use vellum_scenario::prelude::{ME, P0, P1, Resolve, Scenario, THEM, TurnStep, advance_to};

use crate::names::{DUSKWIELDER, SWAMP};

/// A boast ability can be activated only after its creature attacked, and only once each turn
/// ([CR 702.142a]): "'Boast — [Cost]: [Effect]' means '[Cost]: [Effect]. Activate only if this
/// creature attacked this turn and only once each turn.'" Duskwielder boasts after combat
/// damage, for "Target opponent loses 1 life and you gain 1 life."
///
/// [CR 702.142a]: https://yawgatog.com/resources/magic-rules/#R702142a
pub const SCENARIOS: &[Scenario] =
    &[
        Scenario::new("A boast ability works after its creature attacks, and only once each turn")
            .battlefield(P0, &[DUSKWIELDER, SWAMP])
            .library(P0, &[SWAMP])
            .library(P1, &[SWAMP])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.can_activate(DUSKWIELDER, false),
                ME.passes(),
                ME.attacks_with(DUSKWIELDER),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(19),
                ME.can_activate(DUSKWIELDER, true),
                ME.activates(DUSKWIELDER, 0),
                Resolve,
                ME.life(21),
                THEM.life(18),
                ME.can_activate(DUSKWIELDER, false),
            ]),
    ];
