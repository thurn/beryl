//! Zones ([CR 400](https://yawgatog.com/resources/magic-rules/#R400)).

use vellum_engine::state::CounterKind;
use vellum_engine::{DecisionKind, TurnStep, Zone};
use vellum_scenario::{Action, Assertion, P0, P1, Permanent, Pick, Scenario};
use vellum_scenario_types::{Counters, ME, Resolve, THEM, advance_to, stack, wins};

use crate::names;
use crate::tokens::TREASURE_TOKEN;

const CONVERTER: &str = names::CURRENCY_CONVERTER;

/// A card put into a graveyard from exile goes to its owner's
/// ([CR 400.3](https://yawgatog.com/resources/magic-rules/#R4003)): "If an object would go to
/// any library, graveyard, or hand other than its owner's, it goes to its owner's
/// corresponding zone." What the effect then says of "it" is said of that card: a land.
pub const PUT_INTO_GRAVEYARD: &[Scenario] =
    &[
        Scenario::new("A land card put into the graveyard from exile is still the card it was")
            .permanents(
                P0,
                &[
                    Permanent::new(CONVERTER),
                    Permanent::new(names::ISLAND),
                    Permanent::new(names::ISLAND),
                ],
            )
            .hand(P0, &[names::PLAINS])
            .library(P0, &[names::ISLAND, names::ISLAND, names::ISLAND])
            .library(P1, &[names::ISLAND, names::ISLAND])
            .actions(&[
                Action::activate(P0, CONVERTER, 1),
                Action::Resolve,
                Action::choose(P0, DecisionKind::ChooseObject, names::PLAINS),
                Action::Resolve,
                Action::answer(P0, DecisionKind::YesNo, Pick::Yes),
                Action::AdvanceTo {
                    turn: 3,
                    step: TurnStep::PrecombatMain,
                },
                Action::activate(P0, CONVERTER, 2),
                Action::Resolve,
                Action::assert(Assertion::Count {
                    player: P0,
                    zone: Zone::Graveyard,
                    card: Some(names::PLAINS),
                    count: 1,
                }),
                Action::assert(Assertion::Controls {
                    player: P0,
                    card: TREASURE_TOKEN,
                    count: 1,
                }),
            ]),
    ];

/// A hand is a hidden zone
/// ([CR 400.2](https://yawgatog.com/resources/magic-rules/#R4002)): "Hidden zones are zones
/// in which not all players can be expected to see the cards' faces." A player told to look
/// at an empty one sees nothing, and the rest of the effect finds no card
/// ([CR 609.3](https://yawgatog.com/resources/magic-rules/#R6093)).
pub const LOOK_AT: &[Scenario] = &[Scenario::new("Looking at an empty hand finds no card")
    .hand(P0, &[names::ELITE_SPELLBINDER, names::ISLAND])
    .permanents(P0, &[Permanent::new(names::PLAINS); 3])
    .library(P0, &[names::PLAINS])
    .library(P1, &[names::ISLAND])
    .actions(&[
        Action::cast(P0, names::ELITE_SPELLBINDER),
        Action::Resolve,
        Action::Resolve,
        Action::assert(Assertion::Stack { count: 0 }),
        Action::assert(Assertion::Count {
            player: P1,
            zone: Zone::Exile,
            card: None,
            count: 0,
        }),
    ])];

/// A graveyard ability can trigger and return its own card without a source on the
/// battlefield.
pub const RETURN_FROM_GRAVEYARD: &[Scenario] =
    &[
        Scenario::new("a land entering returns it from the graveyard")
            .graveyard(P0, &[names::BLOODGHAST])
            .hand(P0, &[names::SWAMP])
            .actions(&[
                ME.plays(names::SWAMP),
                Resolve,
                ME.yes(),
                ME.controls(names::BLOODGHAST, 1),
                ME.has(Zone::Graveyard, names::BLOODGHAST, 0),
            ]),
    ];

/// Declining to pay life modifies how the land enters the battlefield.
/// [CR 614.12] "Some replacement effects modify how a permanent enters the battlefield."
///
/// [CR 614.12]: https://yawgatog.com/resources/magic-rules/#R61412
pub const DECLINE_LIFE_TO_ENTER_UNTAPPED: &[Scenario] =
    &[
        Scenario::new("Soporific Springs: no life paid, it enters tapped")
            .hand(P0, &[names::SINK_INTO_STUPOR])
            .library(P1, &[names::PLAINS])
            .actions(&[
                ME.plays(names::SINK_INTO_STUPOR),
                ME.no(),
                ME.life(20),
                ME.tapped("Soporific Springs", 1),
            ]),
    ];

/// Returning from a graveyard needs the same object that triggered. A land controlled by
/// the other player does not trigger the ability.
pub const GRAVEYARD_RETURN: &[Scenario] = &[
    Scenario::new("a land entering does not trigger Bloodghast on the battlefield")
        .battlefield(P0, &[names::BLOODGHAST])
        .hand(P0, &[names::SWAMP])
        .actions(&[
            ME.plays(names::SWAMP),
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.done_attacking(),
            stack(0),
            advance_to(1, TurnStep::PostcombatMain),
            ME.controls(names::BLOODGHAST, 1),
        ]),
    Scenario::new("only its owner's land triggers Bloodghast in a graveyard")
        .at(2, P1, TurnStep::PrecombatMain)
        .graveyard(P0, &[names::BLOODGHAST])
        .hand(P0, &[names::SWAMP])
        .hand(P1, &[names::PLAINS])
        .library(P0, &[names::ISLAND])
        .actions(&[
            THEM.plays(names::PLAINS),
            advance_to(2, TurnStep::PostcombatMain),
            ME.has(Zone::Graveyard, names::BLOODGHAST, 1),
            advance_to(3, TurnStep::PrecombatMain),
            ME.plays(names::SWAMP),
            Resolve,
            ME.yes(),
            advance_to(3, TurnStep::PostcombatMain),
            ME.controls(names::BLOODGHAST, 1),
            ME.tapped(names::BLOODGHAST, 0),
        ]),
    Scenario::new("Bloodghast stays in exile when its graveyard trigger resolves")
        .interaction(&[names::TORMODS_CRYPT])
        .graveyard(P0, &[names::BLOODGHAST])
        .hand(P0, &[names::SWAMP])
        .battlefield(P1, &[names::TORMODS_CRYPT])
        .actions(&[
            ME.plays(names::SWAMP),
            THEM.activates(names::TORMODS_CRYPT, 0),
            THEM.targets_player(ME),
            Resolve,
            Resolve,
            ME.yes(),
            advance_to(1, TurnStep::PostcombatMain),
            ME.has(Zone::Exile, names::BLOODGHAST, 1),
            ME.controls(names::BLOODGHAST, 0),
        ]),
];

/// What happens when a player pays or cannot afford the life payment.
pub const PAY_LIFE_TO_ENTER_UNTAPPED: &[Scenario] = &[
    Scenario::new("Soporific Springs enters untapped after its controller pays life")
        .hand(P0, &[names::SINK_INTO_STUPOR])
        .library(P1, &[names::PLAINS])
        .actions(&[
            ME.plays(names::SINK_INTO_STUPOR),
            ME.yes(),
            ME.life(17),
            ME.controls("Soporific Springs", 1),
            ME.tapped("Soporific Springs", 0),
        ]),
    Scenario::new("Soporific Springs enters tapped when its controller cannot pay")
        .life(P0, 2)
        .hand(P0, &[names::SINK_INTO_STUPOR, names::ISLAND])
        .library(P1, &[names::PLAINS])
        .actions(&[
            ME.plays(names::SINK_INTO_STUPOR),
            ME.life(2),
            ME.tapped("Soporific Springs", 1),
        ]),
];

/// A land with an unconditional replacement enters tapped when played.
pub const ENTERS_TAPPED: &[Scenario] = &[Scenario::new("Spara's Headquarters enters tapped")
    .hand(P0, &[names::SPARAS_HEADQUARTERS])
    .library(P1, &[names::PLAINS])
    .actions(&[
        ME.plays(names::SPARAS_HEADQUARTERS),
        ME.tapped(names::SPARAS_HEADQUARTERS, 1),
    ])];

/// Revolt asks whether a permanent its controller controlled left the battlefield this turn
/// ([CR 603.6c](https://yawgatog.com/resources/magic-rules/#R6036c)): "Leaves-the-battlefield
/// abilities trigger when a permanent moves from the battlefield to another zone". A land
/// sacrificed to its own cost counts, a permanent another player controlled does not, and the
/// next turn begins with nothing left. Only the permanent with the ability entering triggers it.
pub const REVOLT: &[Scenario] = &[
    Scenario::new("A fetchland sacrificed this turn turns revolt on")
        .interaction(&[names::MISTY_RAINFOREST])
        .permanents(
            P0,
            &[
                Permanent::new(names::MISTY_RAINFOREST),
                Permanent::new(names::FOREST),
                Permanent::new(names::FOREST),
            ],
        )
        .hand(P0, &[names::SILKWEAVER_ELITE, names::FOREST])
        .library(P0, &[names::FOREST, names::ISLAND, names::PLAINS])
        .library(P1, &[names::PLAINS])
        .actions(&[
            ME.activates(names::MISTY_RAINFOREST, 0),
            Resolve,
            ME.picks_up_to(names::FOREST),
            ME.casts(names::SILKWEAVER_ELITE),
            Resolve,
            Resolve,
            stack(0),
            ME.has_cards(Zone::Hand, 2),
            THEM.has_cards(Zone::Hand, 0),
            // Only the Elite's own entering triggers it.
            ME.plays(names::FOREST),
            stack(0),
            ME.has_cards(Zone::Hand, 1),
        ]),
    Scenario::new("With no permanent left this turn, revolt is off")
        .permanents(P0, &[Permanent::new(names::FOREST); 3])
        .hand(P0, &[names::SILKWEAVER_ELITE])
        .library(P0, &[names::SWAMP, names::PLAINS])
        .library(P1, &[names::PLAINS])
        .actions(&[
            ME.casts(names::SILKWEAVER_ELITE),
            Resolve,
            stack(0),
            ME.controls(names::SILKWEAVER_ELITE, 1),
            ME.has_cards(Zone::Hand, 0),
        ]),
    Scenario::new("Returning your own creature to hand turns revolt on")
        .interaction(&[names::UNSUMMON, names::SNAPCASTER_MAGE])
        .battlefield(
            P0,
            &[
                names::ISLAND,
                names::FOREST,
                names::FOREST,
                names::FOREST,
                names::SNAPCASTER_MAGE,
            ],
        )
        .battlefield(P1, &[crate::props::VANILLA.card])
        .hand(P0, &[names::UNSUMMON, names::SILKWEAVER_ELITE])
        .library(P0, &[names::ISLAND, names::PLAINS])
        .actions(&[
            ME.casts(names::UNSUMMON),
            ME.targets(names::SNAPCASTER_MAGE),
            Resolve,
            ME.casts(names::SILKWEAVER_ELITE),
            Resolve,
            Resolve,
            ME.has(Zone::Hand, names::SNAPCASTER_MAGE, 1),
            ME.has_cards(Zone::Hand, 2),
        ]),
    Scenario::new("An opponent's permanent leaving does not turn on your revolt")
        .interaction(&[names::UNSUMMON])
        .permanents(
            P0,
            &[
                Permanent::new(names::ISLAND),
                Permanent::new(names::FOREST),
                Permanent::new(names::FOREST),
                Permanent::new(names::FOREST),
            ],
        )
        .permanents(P1, &[Permanent::new(names::GRIZZLY_BEARS)])
        .hand(P0, &[names::UNSUMMON, names::SILKWEAVER_ELITE])
        .library(P0, &[names::SWAMP, names::PLAINS])
        .library(P1, &[names::PLAINS])
        .actions(&[
            ME.casts(names::UNSUMMON),
            Resolve,
            THEM.has(Zone::Hand, names::GRIZZLY_BEARS, 1),
            ME.casts(names::SILKWEAVER_ELITE),
            Resolve,
            stack(0),
            ME.has_cards(Zone::Hand, 0),
        ]),
    Scenario::new("Revolt is off again the next turn")
        .interaction(&[names::POLLUTED_DELTA])
        .permanents(
            P0,
            &[
                Permanent::new(names::POLLUTED_DELTA),
                Permanent::new(names::FOREST),
                Permanent::new(names::FOREST),
                Permanent::new(names::FOREST),
            ],
        )
        .hand(P0, &[names::SILKWEAVER_ELITE])
        .library(P0, &[names::ISLAND, names::SWAMP, names::PLAINS])
        .library(P1, &[names::PLAINS, names::PLAINS])
        .actions(&[
            ME.activates(names::POLLUTED_DELTA, 0),
            Resolve,
            ME.picks_up_to(names::ISLAND),
            advance_to(3, TurnStep::PrecombatMain),
            ME.has_cards(Zone::Hand, 2),
            ME.casts(names::SILKWEAVER_ELITE),
            Resolve,
            stack(0),
            ME.has_cards(Zone::Hand, 1),
        ]),
];

/// A static rule change can let a player play land cards from their graveyard
/// ([CR 116.2a](https://yawgatog.com/resources/magic-rules/#R1162a)): "To play a land, a
/// player puts that land onto the battlefield from the zone it was in (usually that player's
/// hand)."
pub const PLAY_LAND_FROM_GRAVEYARD: &[Scenario] = &[
    Scenario::new("Crucible of Worlds lets its controller play a land from their graveyard")
        .battlefield(P0, &[names::CRUCIBLE_OF_WORLDS])
        .graveyard(P0, &[names::PLAINS])
        .library(P0, &[names::ISLAND])
        .library(P1, &[names::ISLAND])
        .actions(&[
            ME.plays(names::PLAINS),
            ME.controls(names::PLAINS, 1),
            ME.has(Zone::Graveyard, names::PLAINS, 0),
        ]),
    Scenario::new("Crucible of Worlds does not let an opponent play lands from their graveyard")
        .battlefield(P0, &[names::CRUCIBLE_OF_WORLDS])
        .graveyard(P1, &[names::PLAINS])
        .library(P0, &[names::ISLAND])
        .library(P1, &[names::ISLAND])
        .actions(&[
            advance_to(2, TurnStep::PrecombatMain),
            THEM.deciding(DecisionKind::Priority, 2),
            THEM.plays(names::ISLAND),
            THEM.controls(names::ISLAND, 1),
            THEM.has(Zone::Graveyard, names::PLAINS, 1),
        ]),
];

/// See [CR 113.7a]: "Once activated or triggered, an ability exists on the stack
/// independently of its source." Cycling resolves even after the discarded card is exiled.
///
/// [CR 113.7a]: https://yawgatog.com/resources/magic-rules/#R1137a
pub const HAND_ACTIVATION: &[Scenario] = {
    const LAND: &str = names::SPARAS_HEADQUARTERS;
    const CRYPT: &str = names::TORMODS_CRYPT;
    &[
        Scenario::new("Cycling still draws after the card is removed from the graveyard")
            .interaction(&[CRYPT])
            .hand(P0, &[LAND])
            .library(P0, &[names::ISLAND])
            .battlefield(P0, &[names::PLAINS; 3])
            .battlefield(P1, &[CRYPT])
            .actions(&[
                ME.activates(LAND, 4),
                stack(1),
                ME.has(Zone::Graveyard, LAND, 1),
                THEM.activates(CRYPT, 0),
                THEM.targets_player(ME),
                Resolve,
                advance_to(1, TurnStep::PostcombatMain),
                ME.has(Zone::Exile, LAND, 1),
                ME.has(Zone::Hand, names::ISLAND, 1),
            ]),
    ]
};

/// Toxic and proliferate together, as Bloated Contaminator has them: unblocked, it gives the
/// player with eight poison counters a ninth for its toxic 1 ([CR 702.164c]): "Combat damage
/// dealt to a player by a creature with toxic causes that creature’s controller to give the
/// player a number of poison counters equal to that creature’s total toxic value". Its trigger
/// then proliferates ([CR 701.34a]): "choose any number of permanents and/or players that have
/// a counter, then give each one additional counter of each kind that permanent or player
/// already has." The player gets a tenth (and the creature with a +1/+1 counter a second), and
/// loses at the next check ([CR 704.5c]): "If a player has ten or more poison
/// counters, that player loses the game."
///
/// [CR 702.164c]: https://yawgatog.com/resources/magic-rules/#R702164c
/// [CR 701.34a]: https://yawgatog.com/resources/magic-rules/#R70134a
/// [CR 704.5c]: https://yawgatog.com/resources/magic-rules/#R7045c
pub const PROLIFERATE: &[Scenario] =
    &[
        Scenario::new("Bloated Contaminator's toxic and proliferate give the tenth poison counter")
            .permanents(
                P0,
                &[
                    Permanent::new(names::BLOATED_CONTAMINATOR),
                    Permanent::new(names::SAVANNAH_LIONS).counters(CounterKind::PlusOne, 1),
                ],
            )
            .player_counters(
                P1,
                &[Counters {
                    kind: CounterKind::Poison,
                    count: 8,
                }],
            )
            .library(P0, &[names::ISLAND])
            .library(P1, &[names::ISLAND])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                Action::pass(P0),
                Action::choose(P0, DecisionKind::Attacker, names::BLOATED_CONTAMINATOR),
                ME.answers(DecisionKind::Attacker, Pick::Done),
                advance_to(1, TurnStep::CombatDamage),
                THEM.player_counters(CounterKind::Poison, 9),
                stack(1),
                Resolve,
                ME.answers(DecisionKind::ChooseUpTo, Pick::Player { player: P1 }),
                ME.answers(
                    DecisionKind::ChooseUpTo,
                    Pick::Card {
                        card: names::SAVANNAH_LIONS,
                    },
                ),
                wins(ME),
            ]),
    ];
