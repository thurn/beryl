//! Library ([CR 401](https://yawgatog.com/resources/magic-rules/#R401)).

use vellum_card::CounterKind;
use vellum_engine::{DecisionKind, TurnStep, Zone};
use vellum_scenario::{Action, Assertion, P0, P1, Permanent, Pick, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM};

use crate::{names, props};

const ISLANDS: &[Permanent] = &[Permanent::new(names::ISLAND); 4];

/// A look at more cards than the library holds looks at them all
/// ([CR 609.3](https://yawgatog.com/resources/magic-rules/#R6093)): "If an effect attempts to
/// do something impossible, it does only as much as possible." Two of the three go to the
/// hand, and the one left goes to the bottom with nothing to arrange
/// ([CR 401.4](https://yawgatog.com/resources/magic-rules/#R4014)): "If an effect puts two
/// or more cards in a specific position in a library at the same time, the owner of those
/// cards may arrange them in any order."
pub const DIG: &[Scenario] =
    &[
        Scenario::new("Looking at the top five cards of a library of three looks at them all")
            .permanents(P0, ISLANDS)
            .hand(P0, &[names::STOCK_UP])
            .library(P0, &[names::PLAINS, props::ARTIFACT.card, names::ISLAND])
            .library(P1, &[names::ISLAND])
            .actions(&[
                Action::cast(P0, names::STOCK_UP),
                Action::Resolve,
                Action::assert(Assertion::Decision {
                    player: P0,
                    kind: DecisionKind::ChooseObject,
                    candidates: 3,
                }),
                Action::choose(P0, DecisionKind::ChooseObject, props::ARTIFACT.card),
                Action::choose(P0, DecisionKind::ChooseObject, names::ISLAND),
                Action::assert(Assertion::Count {
                    player: P0,
                    zone: Zone::Hand,
                    card: None,
                    count: 2,
                }),
                Action::assert(Assertion::Library {
                    player: P0,
                    top: &[names::PLAINS],
                }),
            ]),
    ];

const JACE: &str = names::JACE_THE_MIND_SCULPTOR;

/// Cards put on top of a library one at a time are drawn last first
/// ([CR 401.4](https://yawgatog.com/resources/magic-rules/#R4014)): "the owner of those cards
/// may arrange them in any order." The creature card, put back second, is the top card and
/// the next one drawn.
pub const PUT_BACK: &[Scenario] =
    &[
        Scenario::new("The card put back last is on top and is the next drawn")
            .permanents(P0, &[Permanent::new(JACE)])
            .library(
                P0,
                &[
                    names::ISLAND,
                    names::PLAINS,
                    props::FLIER.card,
                    names::ISLAND,
                    names::ISLAND,
                ],
            )
            .library(P1, &[names::PLAINS, names::PLAINS])
            .actions(&[
                Action::activate(P0, JACE, 1),
                Action::Resolve,
                Action::choose(P0, DecisionKind::ChooseObject, names::PLAINS),
                Action::choose(P0, DecisionKind::ChooseObject, props::FLIER.card),
                Action::assert(Assertion::Library {
                    player: P0,
                    top: &[
                        props::FLIER.card,
                        names::PLAINS,
                        names::ISLAND,
                        names::ISLAND,
                    ],
                }),
                Action::AdvanceTo {
                    turn: 3,
                    step: TurnStep::PrecombatMain,
                },
                Action::assert(Assertion::Count {
                    player: P0,
                    zone: Zone::Hand,
                    card: Some(props::FLIER.card),
                    count: 1,
                }),
            ]),
    ];

/// "Its owner puts it on their choice of the top or bottom of their library": the spell's
/// owner chooses, not the controller of the ability
/// ([CR 400.3](https://yawgatog.com/resources/magic-rules/#R4003)): "If an object would go to
/// any library, graveyard, or hand other than its owner's, it goes to its owner's
/// corresponding zone." A no is the bottom. The Plains in its owner's hand keeps their main
/// phase a decision once the stack is empty.
pub const TOP_OR_BOTTOM: &[Scenario] =
    &[
        Scenario::new("A spell's owner puts it on the bottom of their library")
            .at(2, P1, TurnStep::PrecombatMain)
            .permanents(P0, ISLANDS)
            .hand(P0, &[names::SUBTLETY])
            .permanents(
                P1,
                &[
                    Permanent::new(names::PLAINS),
                    Permanent::new(names::PLAINS),
                    Permanent::new(names::PLAINS),
                ],
            )
            .hand(P1, &[props::FLIER.card, names::PLAINS])
            .library(P1, &[names::ISLAND])
            .actions(&[
                Action::cast(P1, props::FLIER.card),
                Action::cast(P0, names::SUBTLETY),
                Action::Resolve,
                Action::answer(P0, DecisionKind::TargetCount, Pick::Number { n: 1 }),
                Action::Resolve,
                Action::answer(P1, DecisionKind::YesNo, Pick::No),
                Action::assert(Assertion::Library {
                    player: P1,
                    top: &[names::ISLAND, props::FLIER.card],
                }),
                Action::assert(Assertion::Stack { count: 0 }),
            ]),
    ];

/// A creature put second from the top moves there on resolution. The target remains
/// visible on the stack while the other player responds.
pub const SECOND_FROM_TOP: &[Scenario] = &[
    Scenario::new("Oust puts the creature second from the top and its controller gains 3")
        .battlefield(P0, &[names::PLAINS])
        .hand(P0, &[names::OUST, names::PLAINS])
        .battlefield(P1, &[props::FLIER.card])
        .library(P1, &[names::ISLAND, names::PLAINS])
        .actions(&[
            ME.casts(names::OUST),
            THEM.library_top(&[names::ISLAND, props::FLIER.card, names::PLAINS]),
            THEM.has(Zone::Battlefield, props::FLIER.card, 0),
            ME.has(Zone::Graveyard, names::OUST, 1),
            THEM.life(23),
        ]),
    Scenario::new("Oust beneath an opposing counterspell")
        .battlefield(P0, &[names::PLAINS, names::ISLAND, names::ISLAND])
        .hand(P0, &[names::OUST, props::INSTANT.card, names::PLAINS])
        .battlefield(P1, &[props::FLIER.card, names::ISLAND, names::ISLAND])
        .hand(P1, &[props::INSTANT.card])
        .actions(&[
            ME.casts(names::OUST),
            ME.passes(),
            THEM.casts(props::INSTANT.card),
            ME.passes(),
            THEM.controls(props::FLIER.card, 1),
        ]),
];

/// Putting selected cards back in order leaves the last selection on top.
pub const PUT_BACK_IN_ORDER: &[Scenario] =
    &[
        Scenario::new("0 draws three and puts two back in the order chosen")
            .battlefield(P0, &[JACE])
            .hand(P0, &[props::ARTIFACT.card])
            .library(
                P0,
                &[
                    names::ISLAND,
                    names::PLAINS,
                    props::FLIER.card,
                    names::ISLAND,
                ],
            )
            .library(P1, &[names::PLAINS])
            .actions(&[
                ME.activates(JACE, 1), // 0
                Resolve,
                ME.picks(props::ARTIFACT.card),
                ME.picks(names::ISLAND),
                ME.library_top(&[names::ISLAND, props::ARTIFACT.card, names::ISLAND]),
                ME.has_cards(Zone::Hand, 2),
                ME.has_loyalty(JACE, 3),
            ]),
    ];

/// Surveil puts a chosen card into its owner's graveyard or leaves it on top of the library.
pub const SURVEIL: &[Scenario] = &[
    Scenario::new("Surveil puts the top card into the graveyard")
        .hand(P0, &[names::UNDERCITY_SEWERS])
        .library(P0, &[names::PLAINS, names::ISLAND])
        .actions(&[
            ME.plays(names::UNDERCITY_SEWERS),
            Resolve,
            ME.picks_up_to(names::PLAINS),
            ME.has(Zone::Graveyard, names::PLAINS, 1),
            ME.library_top(&[names::ISLAND]),
        ]),
    Scenario::new("Surveil keeps the top card on the library")
        .hand(P0, &[names::UNDERCITY_SEWERS])
        .library(P0, &[names::PLAINS, names::ISLAND])
        .actions(&[
            ME.plays(names::UNDERCITY_SEWERS),
            Resolve,
            ME.done_picking(),
            ME.library_top(&[names::PLAINS, names::ISLAND]),
        ]),
];

const fn curate(name: &'static str, library: &'static [&'static str]) -> Scenario {
    Scenario::new(name)
        .battlefield(P0, &[names::ISLAND, names::ISLAND])
        .hand(P0, &[names::CURATE])
        .library(P0, library)
}

/// Curate draws from the library as arranged by surveil.
pub const SURVEIL_AND_DRAW: &[Scenario] = &[
    curate(
        "Surveil puts both copies into the graveyard before drawing",
        &[names::PLAINS, names::PLAINS, names::ISLAND, names::SWAMP],
    )
    .actions(&[
        ME.casts(names::CURATE),
        Resolve,
        ME.picks_up_to(names::PLAINS),
        ME.picks_up_to(names::PLAINS),
        ME.has(Zone::Graveyard, names::PLAINS, 2),
        ME.has(Zone::Hand, names::ISLAND, 1),
        ME.library_top(&[names::SWAMP]),
    ]),
    curate(
        "Surveil puts one card into the graveyard and draws the other",
        &[names::PLAINS, names::ISLAND, names::SWAMP],
    )
    .actions(&[
        ME.casts(names::CURATE),
        Resolve,
        ME.picks_up_to(names::PLAINS),
        ME.done_picking(),
        ME.has(Zone::Graveyard, names::PLAINS, 1),
        ME.has(Zone::Hand, names::ISLAND, 1),
        ME.library_top(&[names::SWAMP]),
    ]),
    curate(
        "Surveil reorders both kept cards before drawing",
        &[names::PLAINS, names::ISLAND, names::SWAMP],
    )
    .actions(&[
        ME.casts(names::CURATE),
        Resolve,
        ME.done_picking(),
        ME.picks(names::ISLAND),
        ME.has(Zone::Hand, names::ISLAND, 1),
        ME.library_top(&[names::PLAINS, names::SWAMP]),
    ]),
    curate(
        "Surveil keeps two identical cards without a scripted ordering pick",
        &[names::PLAINS, names::PLAINS, names::SWAMP],
    )
    .actions(&[
        ME.casts(names::CURATE),
        Resolve,
        ME.done_picking(),
        ME.has(Zone::Hand, names::PLAINS, 1),
        ME.library_top(&[names::PLAINS, names::SWAMP]),
    ]),
];

/// Moving each revealed land is part of the repeat. The first nonland stays on top and
/// the abilities triggered by each land wait for the upkeep ability to finish.
pub const REVEAL_LANDS_AND_REPEAT: &[Scenario] = &[Scenario::new(
    "A repeated reveal puts each land into the graveyard and stops at the first nonland",
)
.battlefield(P0, &[names::MOUNTAIN; 3])
.hand(P0, &[names::COUNTRYSIDE_CRUSHER])
.library(P0, &[names::MOUNTAIN, names::PLAINS, props::ARTIFACT.card])
.actions(&[
    ME.casts(names::COUNTRYSIDE_CRUSHER),
    Resolve,
    Action::AdvanceTo {
        turn: 3,
        step: TurnStep::Upkeep,
    },
    Resolve,
    Action::order_trigger(P0, names::COUNTRYSIDE_CRUSHER, 1),
    ME.has(Zone::Graveyard, names::MOUNTAIN, 1),
    ME.has(Zone::Graveyard, names::PLAINS, 1),
    ME.library_top(&[props::ARTIFACT.card]),
    Resolve,
    Resolve,
    ME.counters(names::COUNTRYSIDE_CRUSHER, CounterKind::PlusOne, 2),
])];
