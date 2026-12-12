//! Life ([CR 119](https://yawgatog.com/resources/magic-rules/#R119)).

use vellum_card::{Castings, FaceIx};
use vellum_engine::state::CounterKind;
use vellum_engine::{DecisionKind, TurnStep, Zone};
use vellum_scenario::{Action, P0, P1, Permanent, Scenario};

use vellum_scenario_types::{ME, Resolve, THEM, advance_to, wins};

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
/// deal damage at the same time, they cause separate life gain events". One lifelinker dealing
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

const BLOOD: &str = names::EXQUISITE_BLOOD;

/// "Whenever an opponent loses life" triggers once for each life loss event. All the combat
/// damage of a step is dealt at once ([CR 510.2]): "all combat damage that's been assigned is
/// dealt simultaneously", so two attackers make the defending player lose life once, and
/// Exquisite Blood's one gain gives Ajani's Pridemate one counter. Paying life is losing it
/// ([CR 119.4]): "If a player pays life, the payment is subtracted from their life total; in
/// other words, the player loses that much life."
///
/// [CR 510.2]: https://yawgatog.com/resources/magic-rules/#R5102
/// [CR 119.4]: https://yawgatog.com/resources/magic-rules/#R1194
pub const LOSES_LIFE: &[Scenario] = &[
    Scenario::new("Two attackers' combat damage triggers Exquisite Blood once")
        .interaction(&[PRIDEMATE])
        .battlefield(
            P0,
            &[BLOOD, PRIDEMATE, names::GRIZZLY_BEARS, names::GRIZZLY_BEARS],
        )
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(names::GRIZZLY_BEARS),
            ME.attacks_with(names::GRIZZLY_BEARS),
            ME.done_attacking(),
            advance_to(1, TurnStep::PostcombatMain),
            THEM.life(16),
            ME.life(24),
            ME.counters(PRIDEMATE, CounterKind::PlusOne, 1),
        ]),
    Scenario::new("An opponent paying life for Snuff Out triggers Exquisite Blood")
        .interaction(&[names::SNUFF_OUT])
        .battlefield(P0, &[BLOOD])
        .permanents(P0, &[Permanent::new(names::GRIZZLY_BEARS).tapped()])
        .battlefield(P1, &[names::SWAMP])
        .hand(P1, &[names::SNUFF_OUT])
        .actions(&[
            advance_to(2, TurnStep::PrecombatMain),
            Action::Cast {
                player: P1,
                card: names::SNUFF_OUT,
                face: FaceIx::FRONT,
                costs: Castings::only(0),
            },
            THEM.life(16),
            Resolve,
            ME.life(24),
            Resolve,
            ME.has(Zone::Graveyard, names::GRIZZLY_BEARS, 1),
        ]),
    Scenario::new("An opponent losing life to their Thoughtseize triggers Exquisite Blood")
        .interaction(&[names::THOUGHTSEIZE])
        .battlefield(P0, &[BLOOD])
        .hand(P0, &[props::ARTIFACT.card])
        .battlefield(P1, &[names::SWAMP])
        .hand(P1, &[names::THOUGHTSEIZE])
        .actions(&[
            advance_to(2, TurnStep::PrecombatMain),
            THEM.casts(names::THOUGHTSEIZE),
            THEM.targets_player(ME),
            Resolve,
            THEM.life(18),
            Resolve,
            ME.life(22),
            ME.has(Zone::Graveyard, props::ARTIFACT.card, 1),
        ]),
    // Both players lose life at once: at 0 life, Exquisite Blood's controller loses the game
    // as a state-based action before its trigger can resolve (see CR 704.5a).
    Scenario::new("Exquisite Blood's controller at 0 life loses before its trigger resolves")
        .interaction(&[names::BLOOD_TOLL_HARPY])
        .life(P0, 1)
        .battlefield(P0, &[BLOOD, names::SWAMP, names::SWAMP, names::SWAMP])
        .hand(P0, &[names::BLOOD_TOLL_HARPY])
        .actions(&[
            ME.casts(names::BLOOD_TOLL_HARPY),
            Resolve,
            Resolve,
            wins(THEM),
        ]),
];
