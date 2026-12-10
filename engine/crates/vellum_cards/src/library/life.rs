//! Life ([CR 119](https://yawgatog.com/resources/magic-rules/#R119)).

use vellum_engine::state::CounterKind;
use vellum_engine::{DecisionKind, TurnStep, Zone};
use vellum_scenario::{P0, P1, Permanent, Scenario};

use vellum_scenario_types::{ME, THEM, advance_to};

use crate::{names, props};

/// A player who can't gain life gains none from lifelink, and the damage is still dealt
/// ([CR 119.7](https://yawgatog.com/resources/magic-rules/#R1197)): "If an effect says that a
/// player can't gain life, that player can't make an exchange such that the player's life
/// total would become higher". Below 7 life, Griselbrand's ability is not offered, so no
/// priority interrupts combat, and the life totals are read at the opponent's next turn.
pub const CANT_GAIN_LIFE: &[Scenario] =
    &[
        Scenario::new("A player who can't gain life gains nothing from lifelink")
            .interaction(&[names::GRISELBRAND])
            .battlefield(P0, &[names::GRISELBRAND])
            .life(P0, 6)
            .permanents(P1, &[Permanent::new(names::RAMPAGING_FEROCIDON).tapped()])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(names::GRISELBRAND),
                THEM.life(13),
                ME.life(6),
            ]),
    ];

const PRIDEMATE: &str = names::AJANIS_PRIDEMATE;
const LIFELINKER: &str = names::CHILD_OF_NIGHT;
/// A 2/3 with deathtouch and lifelink, whose 2 damage is lethal damage to two blockers.
const SPLITTER: &str = names::GIFTED_AETHERBORN;

/// "Whenever you gain life" triggers once for each life gain event (see [CR 119.9]), and each
/// source with lifelink is its own event ([CR 702.15e]): "If multiple sources with lifelink
/// deal damage at the same time, they cause separate life gain events." One lifelinker dealing
/// combat damage to two blockers at once is one event, and two lifelinkers are two. With
/// deathtouch, 1 damage is lethal, so Gifted Aetherborn deals 1 to each blocker.
///
/// [CR 119.9]: https://yawgatog.com/resources/magic-rules/#R1199
/// [CR 702.15e]: https://yawgatog.com/resources/magic-rules/#R70215e
pub const GAINS_LIFE: &[Scenario] = &[
    Scenario::new("A double-blocked lifelinker gives Ajani's Pridemate one counter")
        .battlefield(P0, &[PRIDEMATE, SPLITTER])
        .battlefield(P1, &[names::GRIZZLY_BEARS, props::VANILLA.card])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(SPLITTER),
            ME.done_attacking(),
            THEM.chooses(DecisionKind::Blocker, names::GRIZZLY_BEARS),
            THEM.chooses(DecisionKind::Blocker, props::VANILLA.card),
            ME.chooses(DecisionKind::DamageDivision, names::GRIZZLY_BEARS),
            ME.chooses(DecisionKind::DamageDivision, props::VANILLA.card),
            advance_to(1, TurnStep::PostcombatMain),
            ME.life(22),
            THEM.has(Zone::Graveyard, names::GRIZZLY_BEARS, 1),
            THEM.has(Zone::Graveyard, props::VANILLA.card, 1),
            ME.counters(PRIDEMATE, CounterKind::PlusOne, 1),
        ]),
    Scenario::new("Two lifelinkers give Ajani's Pridemate two counters")
        .battlefield(P0, &[PRIDEMATE, LIFELINKER, LIFELINKER])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(LIFELINKER),
            ME.attacks_with(LIFELINKER),
            ME.done_attacking(),
            advance_to(1, TurnStep::PostcombatMain),
            ME.life(24),
            THEM.life(16),
            ME.counters(PRIDEMATE, CounterKind::PlusOne, 2),
        ]),
];

