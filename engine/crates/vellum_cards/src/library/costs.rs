//! Costs ([CR 118](https://yawgatog.com/resources/magic-rules/#R118)) paid to cast a spell,
//! activate an ability, or carry out an instruction during resolution.

use vellum_card::{Castings, FaceIx};
use vellum_engine::state::CounterKind;
use vellum_engine::{DecisionKind, TurnStep, Zone};
use vellum_scenario::{Action, Assertion, P0, P1, Permanent, Pick, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM, advance_to, stack};

use crate::{names, props};

const THIRST: &str = names::THIRST_FOR_DISCOVERY;

const fn count(zone: Zone, card: Option<&'static str>, count: u8) -> Action {
    Action::assert(Assertion::Count {
        player: P0,
        zone,
        card,
        count,
    })
}

/// A cost that is an action is the player's to pay with the card they choose
/// ([CR 118.12](https://yawgatog.com/resources/magic-rules/#R11812)): "The action [do
/// something] is a cost, paid when the spell or ability resolves." With two basic land cards
/// in hand, a yes is followed by which of them to discard, and the other effect, the discard
/// of two cards, does not happen.
pub const SCENARIOS: &[Scenario] =
    &[
        Scenario::new("A discard paid as a cost is of the card its player chooses")
            .permanents(P0, &[Permanent::new(names::ISLAND); 3])
            .hand(P0, &[THIRST])
            .library(
                P0,
                &[
                    names::PLAINS,
                    names::ISLAND,
                    props::ARTIFACT.card,
                    names::ISLAND,
                ],
            )
            .library(P1, &[names::ISLAND])
            .actions(&[
                Action::cast(P0, THIRST),
                Action::Resolve,
                Action::answer(P0, DecisionKind::YesNo, Pick::Yes),
                Action::assert(Assertion::Decision {
                    player: P0,
                    kind: DecisionKind::ChooseObject,
                    candidates: 2,
                }),
                Action::choose(P0, DecisionKind::ChooseObject, names::ISLAND),
                count(Zone::Graveyard, Some(names::ISLAND), 1),
                count(Zone::Hand, Some(names::PLAINS), 1),
                count(Zone::Hand, None, 2),
            ]),
    ];

/// The discard happens during casting. [CR 601.2h] "The player pays the total cost."
///
/// [CR 601.2h]: https://yawgatog.com/resources/magic-rules/#R6012h
pub const DISCARD_TO_CAST: &[Scenario] =
    &[
        Scenario::new("discarding a card pays for drawing two cards")
            .battlefield(P0, &[names::MOUNTAIN; 2])
            .hand(P0, &[names::THRILL_OF_POSSIBILITY, names::SWAMP])
            .library(P0, &[names::ISLAND; 3])
            .actions(&[
                ME.casts(names::THRILL_OF_POSSIBILITY),
                ME.has(Zone::Graveyard, names::SWAMP, 1),
                ME.has(Zone::Hand, names::SWAMP, 0),
                Resolve,
                ME.has(Zone::Hand, names::ISLAND, 2),
            ]),
    ];

/// The sacrifice happens during casting. [CR 601.2h] "The player pays the total cost."
///
/// [CR 601.2h]: https://yawgatog.com/resources/magic-rules/#R6012h
pub const SACRIFICE_TO_CAST: &[Scenario] =
    &[
        Scenario::new("sacrificing a creature pays for drawing two cards")
            .battlefield(P0, &[names::SWAMP, props::VANILLA.card])
            .hand(P0, &[names::VILLAGE_RITES])
            .library(P0, &[names::ISLAND; 3])
            .actions(&[
                ME.casts(names::VILLAGE_RITES),
                ME.has(Zone::Graveyard, props::VANILLA.card, 1),
                ME.controls(props::VANILLA.card, 0),
                Resolve,
                ME.has(Zone::Hand, names::ISLAND, 2),
            ]),
    ];

/// Craft ([CR 702.167a]): "It means “[Cost], Exile this permanent, Exile [materials] from among
/// permanents you control and/or cards in your graveyard: Return this card to the battlefield
/// transformed under its owner’s control. Activate only as a sorcery.”" Tithing Blade exiles a
/// creature card from its controller's graveyard and returns as Consuming Sepulcher.
///
/// [CR 702.167a]: https://yawgatog.com/resources/magic-rules/#R702167a
pub const CRAFT: &[Scenario] =
    &[
        Scenario::new("Tithing Blade crafts with a creature card from the graveyard")
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(
                P0,
                &[names::TITHING_BLADE, SWAMP, SWAMP, SWAMP, SWAMP, SWAMP],
            )
            .graveyard(P0, &[CREATURE])
            .actions(&[
                ME.activates(names::TITHING_BLADE, 1),
                stack(1),
                ME.has(Zone::Exile, CREATURE, 1),
                ME.has(Zone::Exile, names::TITHING_BLADE, 1),
                Resolve,
                ME.controls(SEPULCHER, 1),
                ME.has(Zone::Exile, CREATURE, 1),
            ]),
    ];

const SEPULCHER: &str = "Consuming Sepulcher";
const SWAMP: &str = names::SWAMP;

const RANGER: &str = names::QUIRION_RANGER;
const CREATURE: &str = props::VANILLA.card;

/// See [CR 602.5]: "A player can't begin to activate an ability that's prohibited from
/// being activated." A restriction to one activation each turn allows another activation
/// on the opponent's turn, even though the permanent never left the battlefield.
///
/// [CR 602.5]: https://yawgatog.com/resources/magic-rules/#R6025
pub const ONCE_EACH_TURN: &[Scenario] =
    &[Scenario::new("A new turn allows another untap activation")
        .at(1, P0, TurnStep::PostcombatMain)
        .permanents(
            P0,
            &[
                Permanent::new(RANGER).tapped(),
                Permanent::new(CREATURE).tapped(),
                Permanent::new(names::FOREST),
                Permanent::new(names::FOREST),
            ],
        )
        .actions(&[
            ME.activates(RANGER, 0),
            ME.targets(CREATURE),
            Resolve,
            ME.has(Zone::Hand, names::FOREST, 1),
            ME.tapped(CREATURE, 0),
            ME.tapped(RANGER, 1),
            advance_to(2, TurnStep::PrecombatMain),
            THEM.passes(),
            ME.activates(RANGER, 0),
            ME.targets(RANGER),
            ME.has(Zone::Hand, names::FOREST, 2),
            ME.tapped(RANGER, 0),
        ])];

const CHORD: &str = names::CHORD_OF_CALLING;
const BEARS: &str = props::GREEN_CREATURE.card;
const WOLF: &str = props::GREEN_WHITE_CREATURE.card;
const THOPTER: &str = props::COLORLESS_CREATURE.card;

/// Convoke ([CR 702.51a]): "For each colored mana in this spell's total cost, you may tap an
/// untapped creature of that color you control rather than pay that mana. For each generic mana
/// in this spell's total cost, you may tap an untapped creature you control rather than pay that
/// mana." Chord of Calling costs {X}{G}{G}{G}, and its X is chosen before any creature taps
/// ([CR 702.51b]): "The convoke ability isn't an additional or alternative cost and applies only
/// after the total cost of the spell with convoke is determined."
///
/// [CR 702.51a]: https://yawgatog.com/resources/magic-rules/#R70251a
/// [CR 702.51b]: https://yawgatog.com/resources/magic-rules/#R70251b
pub const CONVOKE: &[Scenario] = &[
    // The Bears cast this turn taps for convoke all the same: it is tapped by the spell's
    // cost, not by an ability of its own (see CR 302.6).
    Scenario::new("a creature that entered this turn convokes")
        .battlefield(P0, &[names::FOREST; 4])
        .hand(P0, &[BEARS, CHORD])
        .library(P0, &[THOPTER, names::FOREST])
        .actions(&[
            ME.casts(BEARS),
            Resolve,
            // Two Forests and the Bears pay {G}{G}{G}, so X is 0 and the Bears is the one
            // creature to tap: both are asked of no one.
            ME.casts(CHORD),
            ME.tapped(BEARS, 1),
            ME.tapped(names::FOREST, 4),
            Resolve,
            ME.picks_up_to(THOPTER),
            ME.controls(THOPTER, 1),
        ]),
    // X is 1: the Bears pays a green symbol, the colorless Ornithopter the generic mana, and
    // the two Forests the other two green symbols. The Watchwolf in the library has mana value
    // 2, so the Ornithopter there is the one creature to find.
    Scenario::new("a green creature pays a green symbol and a colorless one generic mana")
        .battlefield(P0, &[names::FOREST, names::FOREST, BEARS, THOPTER])
        .hand(P0, &[CHORD])
        .library(P0, &[WOLF, THOPTER])
        .actions(&[
            ME.casts(CHORD),
            ME.x(1),
            ME.deciding(DecisionKind::ManaPayment, 2),
            ME.chooses(DecisionKind::ManaPayment, BEARS),
            // The Ornithopter is then the one way left to pay the generic mana.
            ME.tapped(names::FOREST, 2),
            ME.tapped(BEARS, 1),
            ME.tapped(THOPTER, 1),
            Resolve,
            ME.deciding(DecisionKind::ChooseUpTo, 2),
            ME.picks_up_to(THOPTER),
            ME.controls(THOPTER, 2),
            ME.has(Zone::Library, WOLF, 1),
        ]),
    // With no mana at all, three green creatures pay the three green symbols, and the fourth
    // stays untapped: there is nothing left for it to pay.
    Scenario::new("creatures cannot pay more than the total cost")
        .battlefield(P0, &[BEARS, BEARS, WOLF, BEARS])
        .hand(P0, &[CHORD])
        .library(P0, &[THOPTER, names::FOREST])
        .actions(&[
            ME.casts(CHORD),
            ME.x(0),
            ME.chooses(DecisionKind::ManaPayment, WOLF),
            // The last two green symbols: two of the Bears, the one kind of creature left.
            ME.tapped(WOLF, 1),
            ME.tapped(BEARS, 2),
            stack(1),
            Resolve,
            ME.picks_up_to(THOPTER),
            ME.controls(THOPTER, 1),
        ]),
    // Six creatures and no land pay {3}{G}{G}{G}: X may be 3 and no more, and Chord finds the
    // creature of mana value 3.
    Scenario::new(
        "six creatures cast Chord of Calling for 3, which finds a creature of mana value 3",
    )
    .battlefield(P0, &[BEARS, BEARS, BEARS, THOPTER, THOPTER, THOPTER])
    .hand(P0, &[CHORD])
    .library(P0, &[props::FLASH_CREATURE.card, names::FOREST])
    .actions(&[
        ME.casts(CHORD),
        ME.deciding(DecisionKind::X, 4),
        ME.x(3),
        ME.chooses(DecisionKind::ManaPayment, BEARS),
        ME.chooses(DecisionKind::ManaPayment, BEARS),
        ME.chooses(DecisionKind::ManaPayment, BEARS),
        // Then only the Ornithopters are left, each the one answer.
        ME.tapped(BEARS, 3),
        ME.tapped(THOPTER, 3),
        Resolve,
        ME.picks_up_to(props::FLASH_CREATURE.card),
        ME.controls(props::FLASH_CREATURE.card, 1),
    ]),
];

const DELVING_CONVOKER: &str = names::HOGAAK_ARISEN_NECROPOLIS;

/// Cards exiled for delve pay the generic mana, and creatures tapped for convoke pay the
/// two hybrid symbols (see CR 702.66a, CR 702.51a and CR 107.4e).
pub const DELVE_AND_CONVOKE: &[Scenario] =
    &[
        Scenario::new("delve and hybrid convoke cast a spell from its own graveyard")
            .battlefield(P0, &[BEARS, WOLF])
            .graveyard(
                P0,
                &[
                    DELVING_CONVOKER,
                    names::SWAMP,
                    names::SWAMP,
                    names::SWAMP,
                    names::SWAMP,
                    names::SWAMP,
                ],
            )
            .actions(&[
                ME.casts(DELVING_CONVOKER),
                ME.chooses(DecisionKind::ManaPayment, WOLF),
                ME.tapped(BEARS, 1),
                ME.tapped(WOLF, 1),
                ME.has(Zone::Exile, names::SWAMP, 5),
                ME.has(Zone::Graveyard, DELVING_CONVOKER, 0),
                Resolve,
                ME.controls(DELVING_CONVOKER, 1),
            ]),
    ];

const LOXODON: &str = names::VENERATED_LOXODON;

/// Creatures that convoked a spell ([CR 702.51a]): Venerated Loxodon remembers the creatures
/// tapped to pay for its convoke cost across entering the battlefield, puts a +1/+1 counter on
/// each still on the battlefield when its enters trigger resolves, and ignores creatures that
/// were tapped for mana rather than for convoke.
///
/// [CR 702.51a]: https://yawgatog.com/resources/magic-rules/#R70251a
pub const CONVOKED: &[Scenario] = &[
    // Two Plains and three creatures pay {4}{W}: all three creatures convoke, and each gets a
    // +1/+1 counter when Venerated Loxodon's enters trigger resolves.
    Scenario::new("each creature that convoked a spell gets a counter")
        .battlefield(P0, &[names::PLAINS, names::PLAINS, BEARS, WOLF, THOPTER])
        .hand(P0, &[LOXODON])
        .actions(&[
            ME.casts(LOXODON),
            ME.chooses(DecisionKind::ManaPayment, WOLF),
            ME.chooses(DecisionKind::ManaPayment, BEARS),
            ME.tapped(WOLF, 1),
            ME.tapped(BEARS, 1),
            ME.tapped(THOPTER, 1),
            ME.tapped(names::PLAINS, 2),
            Resolve,
            Resolve,
            ME.counters(WOLF, CounterKind::PlusOne, 1),
            ME.counters(BEARS, CounterKind::PlusOne, 1),
            ME.counters(THOPTER, CounterKind::PlusOne, 1),
            ME.counters(LOXODON, CounterKind::PlusOne, 0),
        ]),
    // One of the three convoking creatures leaves the battlefield before the enters trigger
    // resolves; only the two still on the battlefield get counters.
    Scenario::new("a convoking creature that left before the trigger resolves gets no counter")
        .battlefield(P0, &[names::PLAINS, names::PLAINS, BEARS, WOLF, THOPTER])
        .battlefield(P1, &[names::ISLAND; 3])
        .hand(P0, &[LOXODON])
        .hand(P1, &[props::REMOVAL.card])
        .actions(&[
            ME.casts(LOXODON),
            ME.chooses(DecisionKind::ManaPayment, WOLF),
            ME.chooses(DecisionKind::ManaPayment, BEARS),
            Resolve,
            ME.passes(),
            THEM.casts(props::REMOVAL.card),
            THEM.targets(THOPTER),
            ME.controls(THOPTER, 0),
            ME.has(Zone::Hand, THOPTER, 1),
            Resolve,
            ME.counters(WOLF, CounterKind::PlusOne, 1),
            ME.counters(BEARS, CounterKind::PlusOne, 1),
            ME.counters(LOXODON, CounterKind::PlusOne, 0),
        ]),
    // Cast with mana alone: no creature convoked it, so none gets a counter.
    Scenario::new("casting with mana alone puts no counters on creatures")
        .battlefield(
            P0,
            &[
                names::PLAINS,
                names::PLAINS,
                names::PLAINS,
                names::PLAINS,
                names::PLAINS,
                BEARS,
            ],
        )
        .hand(P0, &[LOXODON])
        .actions(&[
            ME.casts(LOXODON),
            ME.answers(DecisionKind::ManaPayment, Pick::Done),
            ME.tapped(BEARS, 0),
            ME.tapped(names::PLAINS, 5),
            Resolve,
            Resolve,
            ME.counters(BEARS, CounterKind::PlusOne, 0),
            ME.counters(LOXODON, CounterKind::PlusOne, 0),
        ]),
    // Gold Myr is colorless, so it must tap for {W} mana rather than convoke {4}{W}: it gets
    // no counter even though it was tapped while casting Venerated Loxodon.
    Scenario::new("a creature tapped for mana rather than convoke gets no counter")
        .interaction(&[names::GOLD_MYR])
        .battlefield(
            P0,
            &[
                names::ISLAND,
                names::ISLAND,
                names::ISLAND,
                names::ISLAND,
                names::GOLD_MYR,
            ],
        )
        .hand(P0, &[LOXODON])
        .actions(&[
            ME.casts(LOXODON),
            ME.tapped(names::GOLD_MYR, 1),
            ME.tapped(names::ISLAND, 4),
            Resolve,
            Resolve,
            ME.counters(names::GOLD_MYR, CounterKind::PlusOne, 0),
            ME.counters(LOXODON, CounterKind::PlusOne, 0),
        ]),
];

const ROD: &str = names::CRYSTAL_ROD;
/// A blue spell: a 2/1 creature for {1}{U}.
const BLUE: &str = props::VANILLA.card;

/// Mana an effect offers to take as it resolves ([CR 118.12]): "[A player] may [do
/// something]. If [that player] [does, doesn't, or can't], [effect]." Crystal Rod's player is
/// asked whether to pay {1} and gains 1 life only on a yes, paying by tapping a land in the
/// middle of the resolution ([CR 608.2g]): "If an effect gives a player the option to pay
/// mana, they may activate mana abilities before taking that action." A player without the
/// mana is not asked at all ([CR 118.3]): "A player can't pay a cost without having the
/// necessary resources to pay it fully." The payer is the Rod's controller, whoever cast the
/// blue spell.
///
/// [CR 118.12]: https://yawgatog.com/resources/magic-rules/#R11812
/// [CR 608.2g]: https://yawgatog.com/resources/magic-rules/#R6082g
/// [CR 118.3]: https://yawgatog.com/resources/magic-rules/#R1183
pub const MAY_PAY: &[Scenario] = &[
    Scenario::new("Mana an effect offers is paid by tapping a land as it resolves")
        .battlefield(P0, &[ROD, names::ISLAND, names::ISLAND, names::ISLAND])
        .hand(P0, &[BLUE])
        .library(P0, &[names::PLAINS])
        .library(P1, &[names::ISLAND])
        .actions(&[
            ME.casts(BLUE),
            ME.deciding(DecisionKind::YesNo, 2),
            ME.yes(),
            Resolve,
            ME.life(21),
            ME.tapped(names::ISLAND, 3),
            ME.controls(BLUE, 1),
        ]),
    Scenario::new("Mana an effect offers can be declined")
        .battlefield(P0, &[ROD, names::ISLAND, names::ISLAND, names::ISLAND])
        .hand(P0, &[BLUE])
        .library(P0, &[names::PLAINS])
        .library(P1, &[names::ISLAND])
        .actions(&[
            ME.casts(BLUE),
            ME.no(),
            Resolve,
            ME.life(20),
            ME.tapped(names::ISLAND, 2),
            ME.controls(BLUE, 1),
        ]),
    Scenario::new("A player without the mana an effect offers is not asked")
        .battlefield(P0, &[ROD, names::ISLAND, names::ISLAND])
        .hand(P0, &[BLUE])
        .library(P0, &[names::PLAINS])
        .library(P1, &[names::ISLAND])
        .actions(&[
            ME.casts(BLUE),
            Resolve,
            ME.life(20),
            ME.tapped(names::ISLAND, 2),
            Resolve,
            ME.controls(BLUE, 1),
        ]),
    Scenario::new("The controller of the effect pays when an opponent casts the spell")
        .battlefield(P0, &[ROD, names::ISLAND])
        .battlefield(P1, &[names::ISLAND, names::ISLAND])
        .hand(P1, &[BLUE])
        .library(P0, &[names::PLAINS])
        .library(P1, &[names::PLAINS])
        .at(2, P1, TurnStep::PrecombatMain)
        .actions(&[
            THEM.casts(BLUE),
            ME.deciding(DecisionKind::YesNo, 2),
            ME.yes(),
            Resolve,
            ME.life(21),
            THEM.life(20),
            ME.tapped(names::ISLAND, 1),
            THEM.controls(BLUE, 1),
        ]),
];

const HERALD: &str = names::IT_THAT_HERALDS_THE_END;
const ENDLESS: &str = names::ENDLESS_ONE;

/// The announced X counts toward mana value on the stack (see [CR 202.3e]):
/// "X is treated as the number chosen for it while the object is on the stack."
///
/// [CR 202.3e]: https://yawgatog.com/resources/magic-rules/#R2023e
pub const X_MANA_VALUE_DISCOUNT: &[Scenario] = &[
    Scenario::new("An announced X of seven qualifies for a spell cost reduction")
        .interaction(&[ENDLESS])
        .battlefield(
            P0,
            &[
                HERALD,
                names::ISLAND,
                names::ISLAND,
                names::ISLAND,
                names::ISLAND,
                names::ISLAND,
                names::ISLAND,
            ],
        )
        .hand(P0, &[ENDLESS])
        .actions(&[
            ME.casts(ENDLESS),
            ME.x(7),
            Resolve,
            ME.counters(ENDLESS, CounterKind::PlusOne, 7),
            ME.pt(ENDLESS, 8, 8),
        ]),
    Scenario::new("Two mana value discounts make X payable beyond a gap")
        .interaction(&[ENDLESS])
        .battlefield(
            P0,
            &[
                HERALD,
                HERALD,
                names::ISLAND,
                names::ISLAND,
                names::ISLAND,
                names::ISLAND,
                names::ISLAND,
            ],
        )
        .hand(P0, &[ENDLESS])
        .actions(&[
            ME.pt(HERALD, 3, 3),
            ME.casts(ENDLESS),
            ME.x(7),
            Resolve,
            ME.counters(ENDLESS, CounterKind::PlusOne, 7),
            ME.pt(ENDLESS, 9, 9),
        ]),
    Scenario::new("A Herald leaves an opponent's spell at its full cost")
        .interaction(&[ENDLESS])
        .battlefield(P0, &[names::ISLAND; 7])
        .battlefield(P1, &[HERALD])
        .hand(P0, &[ENDLESS])
        .actions(&[
            ME.casts(ENDLESS),
            ME.x(7),
            ME.tapped(names::ISLAND, 7),
            Resolve,
            ME.pt(ENDLESS, 7, 7),
        ]),
];

const FLUTE: &str = names::DISRUPTOR_FLUTE;
const FORCE: &str = names::FORCE_OF_WILL;
const BAUBLE: &str = names::MISHRAS_BAUBLE;

/// A tax on the named spell is added to its alternative cost (see [CR 601.2f]):
/// "The total cost is the mana cost or alternative cost (as determined in rule 601.2b),
/// plus all additional costs and cost increases, and minus all cost reductions."
///
/// [CR 601.2f]: https://yawgatog.com/resources/magic-rules/#R6012f
pub const NAMED_SPELL_COSTS: &[Scenario] = &[
    Scenario::new("Naming Force of Will adds three mana to its alternative cost")
        .interaction(&[FORCE])
        .at(2, P1, TurnStep::PrecombatMain)
        .battlefield(P0, &[names::ISLAND; 5])
        .battlefield(P1, &[names::PLAINS])
        .hand(P0, &[FLUTE, FORCE, props::UNTARGETED_SPELL.card])
        .hand(P1, &[props::ARTIFACT.card, names::PLAINS])
        .actions(&[
            THEM.passes(),
            ME.casts(FLUTE),
            Resolve,
            ME.names(FORCE),
            THEM.casts(props::ARTIFACT.card),
            Action::Cast {
                player: P0,
                card: FORCE,
                face: FaceIx::FRONT,
                costs: Castings::only(0),
            },
            ME.tapped(names::ISLAND, 5),
            ME.life(19),
            ME.has(Zone::Exile, props::UNTARGETED_SPELL.card, 1),
            THEM.has(Zone::Graveyard, props::ARTIFACT.card, 1),
        ]),
    Scenario::new(
        "The chosen spell costs three more and its abilities are stopped for both players",
    )
    .interaction(&[BAUBLE])
    .battlefield(P0, &[names::ISLAND, names::ISLAND, BAUBLE])
    .battlefield(P1, &[names::ISLAND; 3])
    .hand(P0, &[FLUTE, props::COLORLESS_CREATURE.card, names::ISLAND])
    .hand(P1, &[BAUBLE])
    .library(P1, &[names::ISLAND])
    .actions(&[
        ME.casts(FLUTE),
        Resolve,
        ME.names(BAUBLE),
        // Pass, play the Island, or cast Ornithopter. Bauble cannot be activated.
        ME.deciding(DecisionKind::Priority, 3),
        ME.casts(props::COLORLESS_CREATURE.card),
        Resolve,
        advance_to(2, TurnStep::PrecombatMain),
        THEM.casts(BAUBLE),
        THEM.tapped(names::ISLAND, 3),
        Resolve,
        // Pass or play the Island drawn for turn.
        THEM.deciding(DecisionKind::Priority, 2),
    ]),
];

const OTAWARA: &str = names::OTAWARA_SOARING_CITY;

pub const CHANNEL_REDUCTION: &[Scenario] =
    &[
        Scenario::new("A legendary creature reduces the generic cost of Channel")
            .interaction(&[names::ADELINE_RESPLENDENT_CATHAR])
            .battlefield(
                P0,
                &[
                    names::ISLAND,
                    names::ISLAND,
                    names::ISLAND,
                    names::ADELINE_RESPLENDENT_CATHAR,
                ],
            )
            .battlefield(P1, &[props::VANILLA.card])
            .hand(P0, &[OTAWARA])
            .actions(&[
                ME.activates(OTAWARA, 1),
                ME.targets(props::VANILLA.card),
                ME.has(Zone::Graveyard, OTAWARA, 1),
                Resolve,
                THEM.has(Zone::Hand, props::VANILLA.card, 1),
            ]),
    ];

/// The first spell costs its printed cost. Two spheres each tax the next spell.
pub const SPELL_TAX: &[Scenario] = &[
    Scenario::new("Two spheres each count the caster's earlier spell")
        .battlefield(P0, &[names::ISLAND; 6])
        .battlefield(P1, &[names::DAMPING_SPHERE; 2])
        .hand(P0, &[props::VANILLA.card; 2])
        .actions(&[
            ME.casts(props::VANILLA.card),
            Resolve,
            ME.tapped(names::ISLAND, 2),
            ME.casts(props::VANILLA.card),
            Resolve,
            ME.tapped(names::ISLAND, 6),
            ME.controls(props::VANILLA.card, 2),
        ]),
    Scenario::new("A sphere counts itself as the third spell")
        .battlefield(P0, &[names::ISLAND; 10])
        .hand(
            P0,
            &[
                props::VANILLA.card,
                props::VANILLA.card,
                names::DAMPING_SPHERE,
                props::EQUIPMENT.card,
            ],
        )
        .actions(&[
            ME.casts(props::VANILLA.card),
            Resolve,
            ME.casts(props::VANILLA.card),
            Resolve,
            ME.casts(names::DAMPING_SPHERE),
            Resolve,
            ME.tapped(names::ISLAND, 6),
            ME.casts(props::EQUIPMENT.card),
            Resolve,
            ME.tapped(names::ISLAND, 10),
        ]),
    Scenario::new("A sphere's tax leaves the spell's mana value unchanged")
        .interaction(&[names::SPELL_SNARE])
        .battlefield(
            P0,
            &[
                names::DAMPING_SPHERE,
                names::ISLAND,
                names::ISLAND,
                names::ISLAND,
                names::ISLAND,
            ],
        )
        .battlefield(P1, &[names::ISLAND])
        .hand(P0, &[props::EQUIPMENT.card, props::VANILLA.card])
        .hand(P1, &[names::SPELL_SNARE])
        .actions(&[
            ME.casts(props::EQUIPMENT.card),
            Resolve,
            ME.casts(props::VANILLA.card),
            THEM.casts(names::SPELL_SNARE),
            ME.has(Zone::Graveyard, props::VANILLA.card, 1),
        ]),
];

/// The spell cap counts noncreature spells without limiting creature spells.
pub const SPELL_CAP: &[Scenario] = &[
    Scenario::new("One noncreature spell does not stop two creature spells")
        .battlefield(
            P0,
            &[
                names::DEAFENING_SILENCE,
                names::PLAINS,
                names::ISLAND,
                names::ISLAND,
                names::ISLAND,
                names::ISLAND,
            ],
        )
        .hand(
            P0,
            &[
                props::ARTIFACT.card,
                props::VANILLA.card,
                props::VANILLA.card,
            ],
        )
        .actions(&[
            ME.casts(props::ARTIFACT.card),
            Resolve,
            ME.casts(props::VANILLA.card),
            Resolve,
            ME.casts(props::VANILLA.card),
            Resolve,
            ME.controls(props::VANILLA.card, 2),
        ]),
    Scenario::new("Casting Deafening Silence uses the noncreature spell for the turn")
        .battlefield(P0, &[names::PLAINS; 2])
        .hand(
            P0,
            &[
                names::DEAFENING_SILENCE,
                props::EQUIPMENT.card,
                names::ISLAND,
            ],
        )
        .actions(&[
            ME.casts(names::DEAFENING_SILENCE),
            Resolve,
            ME.deciding(DecisionKind::Priority, 2),
        ]),
    Scenario::new("Deafening Silence allows an evoked creature after a noncreature spell")
        .interaction(&[names::SOLITUDE])
        .battlefield(P0, &[names::PLAINS])
        .battlefield(P1, &[props::VANILLA.card])
        .hand(
            P0,
            &[names::DEAFENING_SILENCE, names::SOLITUDE, props::FLIER.card],
        )
        .actions(&[
            ME.casts(names::DEAFENING_SILENCE),
            Resolve,
            Action::Cast {
                player: P0,
                card: names::SOLITUDE,
                face: FaceIx::FRONT,
                costs: Castings::only(0),
            },
            ME.has(Zone::Exile, props::FLIER.card, 1),
            Resolve,
            ME.chooses(DecisionKind::TriggerOrder, names::SOLITUDE),
            ME.target_count(1),
            Resolve,
            Resolve,
            ME.has(Zone::Graveyard, names::SOLITUDE, 1),
        ]),
    Scenario::new("A countered noncreature spell still counts against the cap")
        .battlefield(
            P0,
            &[names::DEAFENING_SILENCE, names::PLAINS, names::PLAINS],
        )
        .battlefield(P1, &[names::ISLAND; 2])
        .hand(
            P0,
            &[props::EQUIPMENT.card, props::EQUIPMENT.card, names::ISLAND],
        )
        .hand(P1, &[names::COUNTERSPELL])
        .actions(&[
            ME.casts(props::EQUIPMENT.card),
            THEM.casts(names::COUNTERSPELL),
            ME.has(Zone::Graveyard, props::EQUIPMENT.card, 1),
            ME.deciding(DecisionKind::Priority, 2),
        ]),
    Scenario::new("The controller is limited to one noncreature spell")
        .battlefield(
            P0,
            &[names::DEAFENING_SILENCE, names::PLAINS, names::PLAINS],
        )
        .hand(
            P0,
            &[props::EQUIPMENT.card, props::EQUIPMENT.card, names::ISLAND],
        )
        .actions(&[
            ME.casts(props::EQUIPMENT.card),
            Resolve,
            ME.deciding(DecisionKind::Priority, 2),
        ]),
    Scenario::new("The controller's opponent is also limited to one noncreature spell")
        .at(2, P1, TurnStep::PrecombatMain)
        .battlefield(P0, &[names::DEAFENING_SILENCE])
        .battlefield(P1, &[names::PLAINS; 2])
        .hand(
            P1,
            &[props::EQUIPMENT.card, props::EQUIPMENT.card, names::ISLAND],
        )
        .actions(&[
            THEM.casts(props::EQUIPMENT.card),
            Resolve,
            THEM.deciding(DecisionKind::Priority, 2),
        ]),
];
