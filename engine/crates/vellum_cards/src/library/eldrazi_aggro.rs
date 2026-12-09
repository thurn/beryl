//! Interactions among cards in the Legacy Eldrazi Aggro deck.

use vellum_engine::state::CounterKind;
use vellum_engine::{DecisionKind, TurnStep, Zone};
use vellum_scenario::{Action, P0, P1, Permanent, Pick, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM, advance_to, stack};

use crate::{names, props};

const EYE: &str = names::EYE_OF_UGIN;
const TEMPLE: &str = names::ELDRAZI_TEMPLE;
const TOMB: &str = names::ANCIENT_TOMB;
const CHALICE: &str = names::CHALICE_OF_THE_VOID;
const SEER: &str = names::THOUGHT_KNOT_SEER;
const BATTLEMAGE: &str = names::WASTESCAPE_BATTLEMAGE;
const ROD: &str = names::NULL_ROD;
const FLUTE: &str = names::DISRUPTOR_FLUTE;
const PETAL: &str = names::LOTUS_PETAL;
const HERALD: &str = names::IT_THAT_HERALDS_THE_END;
const COMMAND: &str = names::KOZILEKS_COMMAND;
const COUNTRYSIDE: &str = names::ABUNDANT_COUNTRYSIDE;
const WAIL: &str = names::WARPING_WAIL;
const OBLIGATOR: &str = names::ELDRAZI_OBLIGATOR;
const DISMEMBER: &str = names::DISMEMBER;
const CREATURE: &str = props::GREEN_CREATURE.card;
const ARTIFACT: &str = props::ARTIFACT.card;
const ISLAND: &str = names::ISLAND;

const fn mode(n: u64) -> Action {
    ME.answers(DecisionKind::Mode, Pick::Number { n })
}

pub const CHALICE_DISCOUNTS: &[Scenario] =
    &[
        Scenario::new("Eye and Temple reduce payments without changing mana value for Chalice")
            .interaction(&[EYE, TEMPLE, SEER, BATTLEMAGE, names::STRIP_MINE])
            .permanents(
                P0,
                &[Permanent::new(CHALICE).counters(CounterKind::Charge, 1)],
            )
            .battlefield(P0, &[EYE, TEMPLE, names::STRIP_MINE])
            .hand(P0, &[SEER, BATTLEMAGE])
            .actions(&[
                ME.casts(SEER),
                ME.tapped(TEMPLE, 1),
                stack(1),
                Resolve,
                Resolve,
                ME.controls(SEER, 1),
                ME.casts(BATTLEMAGE),
                ME.tapped(names::STRIP_MINE, 1),
                stack(1),
                Resolve,
                ME.controls(BATTLEMAGE, 1),
            ]),
    ];

pub const SEER_DISMEMBER: &[Scenario] =
    &[
        Scenario::new("Dismember in response to Seer's enter trigger gives it a new card to exile")
            .interaction(&[TOMB, DISMEMBER])
            .battlefield(P0, &[TOMB, TOMB])
            .battlefield(P1, &[names::SWAMP; 3])
            .hand(P0, &[SEER])
            .hand(P1, &[DISMEMBER, CREATURE])
            .library(P1, &[ARTIFACT, ISLAND])
            .actions(&[
                ME.casts(SEER),
                Resolve,
                stack(1),
                ME.passes(),
                THEM.casts(DISMEMBER),
                THEM.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                Resolve,
                ME.has(Zone::Graveyard, SEER, 1),
                Resolve,
                THEM.has(Zone::Hand, ARTIFACT, 1),
                Resolve,
                ME.picks(ARTIFACT),
                THEM.has(Zone::Exile, ARTIFACT, 1),
            ]),
    ];

pub const ROD_FLUTE_CHALICE: &[Scenario] =
    &[
        Scenario::new("Null Rod stops Petal while Flute taxes spells and Chalice still counters")
            .interaction(&[FLUTE, PETAL, CHALICE])
            .battlefield(
                P0,
                &[
                    ROD,
                    PETAL,
                    CHALICE,
                    names::PLAINS,
                    names::PLAINS,
                    names::PLAINS,
                    names::PLAINS,
                    names::PLAINS,
                ],
            )
            .hand(P0, &[FLUTE, PETAL, ARTIFACT])
            .actions(&[
                ME.casts(FLUTE),
                Resolve,
                ME.names(ARTIFACT),
                // The named spell needs four mana, and the last three Plains cannot use Petal.
                ME.deciding(DecisionKind::Priority, 2),
                ME.casts(PETAL),
                stack(2),
                Resolve,
                ME.has(Zone::Graveyard, PETAL, 1),
                ME.controls(PETAL, 1),
                ME.has(Zone::Hand, ARTIFACT, 1),
            ]),
    ];

pub const HERALD_TOKENS: &[Scenario] = &[Scenario::new(
    "Herald discounts Command at X equals five and buffs Changeling and Scion tokens",
)
.interaction(&[COMMAND, COUNTRYSIDE, TOMB, WAIL])
.battlefield(P0, &[HERALD, COUNTRYSIDE, TOMB, TOMB, TOMB])
.hand(P0, &[COMMAND, WAIL])
.library(P0, &[ISLAND; 8])
.library(P1, &[ISLAND; 8])
.actions(&[
    ME.casts(COMMAND),
    mode(0),
    mode(3),
    ME.x(5),
    ME.targets_player(ME),
    ME.tapped(TOMB, 3),
    Resolve,
    ME.token_pt("Eldrazi Spawn Token", 1, 2),
    advance_to(1, TurnStep::BeginningOfCombat),
    ME.passes(),
    ME.done_attacking(),
    advance_to(3, TurnStep::PrecombatMain),
    ME.activates(COUNTRYSIDE, 2),
    Resolve,
    ME.token_pt("Shapeshifter Token", 2, 2),
    advance_to(3, TurnStep::BeginningOfCombat),
    ME.passes(),
    ME.done_attacking(),
    advance_to(5, TurnStep::PrecombatMain),
    ME.casts(WAIL),
    mode(2),
    Resolve,
    ME.token_pt("Eldrazi Scion Token", 2, 2),
])];

pub const OBLIGATOR_PAYMENT: &[Scenario] =
    &[
        Scenario::new("Ancient Tomb funds Obligator's payment after Eye reduces the spell")
            .interaction(&[EYE, TOMB])
            .battlefield(P0, &[EYE, names::MOUNTAIN, TOMB])
            .permanents(P1, &[Permanent::new(CREATURE).tapped()])
            .hand(P0, &[OBLIGATOR])
            .actions(&[
                ME.casts(OBLIGATOR),
                ME.tapped(TOMB, 0),
                Resolve,
                ME.yes(),
                ME.tapped(TOMB, 1),
                ME.controls(CREATURE, 1),
                ME.tapped(CREATURE, 0),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(CREATURE),
                ME.done_attacking(),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(18),
            ]),
    ];

#[cfg(test)]
mod tests {
    use vellum_engine::card::{Castings, FaceIx};

    use super::*;
    use crate::CARDS;

    const COUNTERSPELL: &str = names::COUNTERSPELL;

    const COUNTERED_KICKERS: &[Scenario] = &[Scenario::new(
        "Eye discounts both kickers and they resolve after Battlemage is countered",
    )
    .interaction(&[EYE, TEMPLE])
    .battlefield(P0, &[EYE, TEMPLE, names::FOREST, ISLAND])
    .battlefield(P1, &[ARTIFACT, CREATURE, ISLAND, ISLAND])
    .hand(P0, &[BATTLEMAGE])
    .hand(P1, &[COUNTERSPELL])
    .actions(&[
        Action::Cast {
            player: P0,
            card: BATTLEMAGE,
            face: FaceIx::FRONT,
            costs: Castings::only(0).with(1),
        },
        Action::order_trigger(P0, BATTLEMAGE, 1),
        stack(3),
        THEM.casts(COUNTERSPELL),
        Resolve,
        ME.has(Zone::Graveyard, BATTLEMAGE, 1),
        Resolve,
        THEM.has(Zone::Exile, ARTIFACT, 1),
        THEM.has(Zone::Hand, CREATURE, 1),
    ])];

    const TEMPLE_PAYMENT: &[Scenario] =
        &[
            Scenario::new("Temple makes unrestricted mana for the resolving Obligator trigger")
                .interaction(&[EYE, TEMPLE, names::STRIP_MINE])
                .battlefield(P0, &[EYE, names::MOUNTAIN, TEMPLE, names::STRIP_MINE])
                .permanents(P1, &[Permanent::new(CREATURE).tapped()])
                .hand(P0, &[OBLIGATOR])
                .actions(&[
                    ME.casts(OBLIGATOR),
                    ME.tapped(TEMPLE, 0),
                    Resolve,
                    ME.yes(),
                    ME.tapped(TEMPLE, 1),
                    ME.tapped(names::STRIP_MINE, 1),
                    ME.controls(CREATURE, 1),
                    ME.tapped(CREATURE, 0),
                ]),
        ];

    #[test]
    fn countering_battlemage_leaves_both_cast_triggers() {
        for scenario in COUNTERED_KICKERS {
            vellum_scenario::plays_alike_in_both_layouts(&CARDS, scenario).unwrap();
        }
    }

    #[test]
    fn temple_pays_unrestricted_mana_during_obligator_resolution() {
        for scenario in TEMPLE_PAYMENT {
            vellum_scenario::plays_alike_in_both_layouts(&CARDS, scenario).unwrap();
        }
    }
}
