//! Replacement effects ([CR 614](https://yawgatog.com/resources/magic-rules/#R614)).

use vellum_engine::{DecisionKind, Seat, TurnStep, Zone, state::CounterKind};
use vellum_scenario::{Action, Assertion, P0, P1, Permanent, Pick, Scenario};
use vellum_scenario_types::{ME, Player, Resolve, SnapshotRef, THEM};

use crate::names;

/// Effects that say a permanent "enters with" counters are replacement effects ([CR 614.1c]).
///
/// [CR 614.1c]: https://yawgatog.com/resources/magic-rules/#R6141c
pub const ENTERS_WITH_COUNTERS: &[Scenario] = &[Scenario::new("it enters with ten ice counters")
    .hand(P0, &[names::DARK_DEPTHS])
    .actions(&[
        ME.plays(names::DARK_DEPTHS),
        ME.counters(names::DARK_DEPTHS, CounterKind::Ice, 10),
    ])];

const JACE: &str = names::JACE_VRYNS_PRODIGY;
const TELEPATH: &str = "Jace, Telepath Unbound";
const IMPERSONATOR: &str = names::CLEVER_IMPERSONATOR;

const fn mana_value(player: Player, value: u8) -> Action {
    Action::assert(Assertion::ManaValue {
        object: SnapshotRef {
            zone: Zone::Battlefield,
            player: player.0,
            name: Some(TELEPATH),
            index: 0,
        },
        value,
    })
}

/// `XMage`'s [CleverImpersonatorTest.testCopyPlaneswalker] copies transformed Liliana
/// and checks loyalty. [TokenCopyTest.testCopyTransformedDFC] checks mana value for
/// token copies. Here the original is transformed Jace and the copy is a card.
///
/// [CleverImpersonatorTest.testCopyPlaneswalker]: https://github.com/magefree/mage/blob/987fd4e9c73e9f113e235f8d8f98628f2d391667/Mage.Tests/src/test/java/org/mage/test/cards/copy/CleverImpersonatorTest.java#L54-L83
/// [TokenCopyTest.testCopyTransformedDFC]: https://github.com/magefree/mage/blob/987fd4e9c73e9f113e235f8d8f98628f2d391667/Mage.Tests/src/test/java/org/mage/test/cards/copy/TokenCopyTest.java#L100-L115
pub const COPIES_TRANSFORMED_PERMANENT: &[Scenario] =
    &[Scenario::new("Clever Impersonator copies transformed Jace")
        .interaction(&[JACE])
        .battlefield(P0, &[names::ISLAND; 4])
        .permanents(P1, &[Permanent::new(JACE).transformed()])
        .hand(P0, &[IMPERSONATOR])
        .actions(&[
            ME.casts(IMPERSONATOR),
            Resolve,
            ME.picks_up_to(TELEPATH),
            THEM.controls(TELEPATH, 1),
            ME.controls(TELEPATH, 1),
            mana_value(THEM, 2),
            mana_value(ME, 0),
        ])];

const DOUBLING_SEASON: &str = names::DOUBLING_SEASON;
const HARDENED_SCALES: &str = names::HARDENED_SCALES;
const MIND_SCULPTOR: &str = crate::props::PLANESWALKER.card;
const EMPEROR: &str = names::THE_WANDERING_EMPEROR;
const SAGA: &str = names::THE_ELDEST_REBORN;
const STUDENT: &str = names::STUDENT_OF_WARFARE;
const SHIMMERER: &str = names::ADAPTIVE_SHIMMERER;
const VANILLA: &str = crate::props::VANILLA.card;

/// A replacement of the counters an effect puts on a permanent ("If an effect would put one or
/// more counters on a permanent you control"). A planeswalker's printed loyalty and the
/// counters a permanent enters with (a Saga's first lore counter among them) are put by an
/// effect, so they are doubled; a loyalty ability's cost and counters on an opponent's
/// permanent are not.
pub const DOUBLED_COUNTERS: &[Scenario] = &[
    Scenario::new("Doubling Season doubles a planeswalker's loyalty but not its loyalty cost")
        .battlefield(
            P0,
            &[
                DOUBLING_SEASON,
                names::ISLAND,
                names::ISLAND,
                names::ISLAND,
                names::ISLAND,
            ],
        )
        .hand(P0, &[MIND_SCULPTOR])
        .library(P0, &[names::ISLAND])
        .library(P1, &[names::ISLAND, names::PLAINS])
        .actions(&[
            ME.casts(MIND_SCULPTOR),
            Resolve,
            ME.has_loyalty(MIND_SCULPTOR, 6),
            ME.activates(MIND_SCULPTOR, 0),
            Action::answer(P0, DecisionKind::Target, Pick::Player { player: P1 }),
            ME.has_loyalty(MIND_SCULPTOR, 8),
            Resolve,
            Action::answer(P0, DecisionKind::YesNo, Pick::No),
            ME.has_loyalty(MIND_SCULPTOR, 8),
        ]),
    Scenario::new("Doubling Season doubles the counters a permanent enters with")
        .interaction(&[names::DARK_DEPTHS])
        .battlefield(P0, &[DOUBLING_SEASON])
        .hand(P0, &[names::DARK_DEPTHS])
        .actions(&[
            ME.plays(names::DARK_DEPTHS),
            ME.counters(names::DARK_DEPTHS, CounterKind::Ice, 20),
        ]),
    Scenario::new("Doubling Season doubles counters an opponent's effect puts on your creature")
        .interaction(&[EMPEROR])
        .battlefield(P0, &[DOUBLING_SEASON, VANILLA])
        .battlefield(P1, &[EMPEROR])
        .library(P0, &[names::PLAINS, names::PLAINS])
        .library(P1, &[names::PLAINS, names::PLAINS])
        .at(2, P1, TurnStep::PrecombatMain)
        .actions(&[
            THEM.activates(EMPEROR, 1),
            THEM.target_count(1),
            Resolve,
            ME.counters(VANILLA, CounterKind::PlusOne, 2),
        ]),
    Scenario::new("Doubling Season does not double counters put on an opponent's creature")
        .interaction(&[EMPEROR])
        .battlefield(
            P0,
            &[
                DOUBLING_SEASON,
                names::PLAINS,
                names::PLAINS,
                names::PLAINS,
                names::PLAINS,
            ],
        )
        .hand(P0, &[EMPEROR])
        .battlefield(P1, &[VANILLA])
        .library(P0, &[names::PLAINS, names::PLAINS])
        .library(P1, &[names::PLAINS, names::PLAINS])
        .actions(&[
            ME.casts(EMPEROR),
            Resolve,
            ME.has_loyalty(EMPEROR, 6),
            ME.activates(EMPEROR, 1),
            ME.target_count(1),
            Resolve,
            THEM.counters(VANILLA, CounterKind::PlusOne, 1),
            ME.has_loyalty(EMPEROR, 7),
        ]),
    // A Saga's first lore counter comes from an intrinsic replacement effect, as a
    // planeswalker's loyalty does (CR 715.3a, CR 306.5b), so it is doubled and chapters I and II
    // both trigger.
    Scenario::new("Doubling Season doubles a Saga's first lore counter")
        .interaction(&[SAGA])
        .battlefield(
            P0,
            &[
                DOUBLING_SEASON,
                names::SWAMP,
                names::SWAMP,
                names::SWAMP,
                names::SWAMP,
                names::SWAMP,
            ],
        )
        .hand(P0, &[SAGA])
        .library(P0, &[names::SWAMP; 3])
        .library(P1, &[names::ISLAND; 3])
        .hand(P1, &[names::PLAINS])
        .actions(&[
            ME.casts(SAGA),
            Resolve,
            ME.chooses(DecisionKind::TriggerOrder, SAGA),
            ME.counters(SAGA, CounterKind::Lore, 2),
            Resolve,
            Resolve,
            THEM.has(Zone::Graveyard, names::PLAINS, 1),
        ]),
];

/// A replacement that adds to the +1/+1 counters put on a creature, whatever puts them.
pub const PLUS_ONE_COUNTER: &[Scenario] = &[
    Scenario::new("Hardened Scales makes one +1/+1 counter two")
        .interaction(&[EMPEROR])
        .battlefield(P0, &[HARDENED_SCALES, EMPEROR, VANILLA])
        .library(P0, &[names::PLAINS, names::PLAINS])
        .library(P1, &[names::PLAINS, names::PLAINS])
        .actions(&[
            ME.activates(EMPEROR, 1),
            ME.target_count(1),
            Resolve,
            ME.counters(VANILLA, CounterKind::PlusOne, 2),
        ]),
    Scenario::new("Hardened Scales leaves counters of another kind unchanged")
        .interaction(&[STUDENT])
        .battlefield(P0, &[HARDENED_SCALES, STUDENT, names::PLAINS])
        .actions(&[
            ME.activates(STUDENT, 0),
            Resolve,
            ME.counters(STUDENT, CounterKind::Level, 1),
            ME.counters(STUDENT, CounterKind::PlusOne, 0),
        ]),
    Scenario::new("Hardened Scales adds one to the +1/+1 counters a creature enters with")
        .interaction(&[SHIMMERER])
        .battlefield(
            P0,
            &[
                HARDENED_SCALES,
                names::FOREST,
                names::FOREST,
                names::FOREST,
                names::FOREST,
                names::FOREST,
            ],
        )
        .hand(P0, &[SHIMMERER])
        .actions(&[
            ME.casts(SHIMMERER),
            Resolve,
            ME.counters(SHIMMERER, CounterKind::PlusOne, 4),
            ME.pt(SHIMMERER, 4, 4),
        ]),
];

/// A prohibition takes precedence over an effect directing a move (see [CR 101.2]):
/// "the 'can't' effect takes precedence." Reanimate still carries out its life loss.
///
/// [CR 101.2]: https://yawgatog.com/resources/magic-rules/#R1012
pub const PROHIBITED_ENTRY: &[Scenario] = &[
    Scenario::new("Grafdigger's Cage keeps Reanimate's target in its graveyard")
        .interaction(&[names::REANIMATE])
        .battlefield(P0, &[names::SWAMP])
        .battlefield(P1, &[names::GRAFDIGGERS_CAGE])
        .hand(P0, &[names::REANIMATE])
        .graveyard(P1, &[VANILLA])
        .actions(&[
            ME.casts(names::REANIMATE),
            Resolve,
            THEM.has(Zone::Graveyard, VANILLA, 1),
            ME.controls(VANILLA, 0),
            ME.life(18),
        ]),
    Scenario::new("Grafdigger's Cage keeps Dryad Arbor in the library and Zenith still shuffles")
        .interaction(&[names::GREEN_SUNS_ZENITH, names::DRYAD_ARBOR])
        .battlefield(P0, &[names::FOREST])
        .battlefield(P1, &[names::GRAFDIGGERS_CAGE])
        .hand(P0, &[names::GREEN_SUNS_ZENITH])
        .library(P0, &[names::DRYAD_ARBOR, names::FOREST])
        .actions(&[
            ME.casts(names::GREEN_SUNS_ZENITH),
            Resolve,
            ME.picks_up_to(names::DRYAD_ARBOR),
            ME.controls(names::DRYAD_ARBOR, 0),
            ME.has(Zone::Library, names::DRYAD_ARBOR, 1),
            ME.has(Zone::Library, names::GREEN_SUNS_ZENITH, 1),
        ]),
    Scenario::new("Grafdigger's Cage also blocks its controller's Reanimate")
        .interaction(&[names::REANIMATE])
        .battlefield(P0, &[names::SWAMP, names::GRAFDIGGERS_CAGE])
        .hand(P0, &[names::REANIMATE])
        .graveyard(P0, &[VANILLA])
        .actions(&[
            ME.casts(names::REANIMATE),
            Resolve,
            ME.has(Zone::Graveyard, VANILLA, 1),
            ME.controls(VANILLA, 0),
        ]),
    Scenario::new(
        "Grafdigger's Cage allows Crop Rotation to put a basic land onto the battlefield",
    )
    .interaction(&[names::CROP_ROTATION])
    .battlefield(P0, &[names::FOREST])
    .battlefield(P1, &[names::GRAFDIGGERS_CAGE])
    .hand(P0, &[names::CROP_ROTATION])
    .library(P0, &[names::ISLAND])
    .actions(&[
        ME.casts(names::CROP_ROTATION),
        Resolve,
        ME.picks_up_to(names::ISLAND),
        ME.controls(names::ISLAND, 1),
    ]),
    flashback_with_cage(
        P1,
        "Grafdigger's Cage overrides Snapcaster Mage's flashback grant",
    ),
    flashback_with_cage(
        P0,
        "Grafdigger's Cage also blocks its controller's flashback",
    ),
];

const fn flashback_with_cage(owner: Seat, title: &'static str) -> Scenario {
    const ACTIONS: &[Action] = &[
        ME.casts(names::SNAPCASTER_MAGE),
        Resolve,
        Resolve,
        Action::assert(Assertion::CastAvailable {
            player: P0,
            zone: Zone::Graveyard,
            card: crate::props::SORCERY.card,
            available: false,
        }),
        ME.casts(names::NATURALIZE),
        Resolve,
        Action::assert(Assertion::CastAvailable {
            player: P0,
            zone: Zone::Graveyard,
            card: crate::props::SORCERY.card,
            available: true,
        }),
    ];
    const LANDS: &[&str] = &[
        names::ISLAND,
        names::ISLAND,
        names::FOREST,
        names::FOREST,
        names::PLAINS,
        names::PLAINS,
    ];
    let scenario = Scenario::new(title)
        .interaction(&[names::SNAPCASTER_MAGE, names::NATURALIZE])
        .hand(P0, &[names::SNAPCASTER_MAGE, names::NATURALIZE])
        .graveyard(P0, &[crate::props::SORCERY.card])
        .actions(ACTIONS);
    match owner {
        P0 => scenario.battlefield(
            P0,
            &[
                names::ISLAND,
                names::ISLAND,
                names::FOREST,
                names::FOREST,
                names::PLAINS,
                names::PLAINS,
                names::GRAFDIGGERS_CAGE,
            ],
        ),
        _ => scenario
            .battlefield(P0, LANDS)
            .battlefield(owner, &[names::GRAFDIGGERS_CAGE]),
    }
}

const COLOSSUS: &str = names::DARKSTEEL_COLOSSUS;

/// A card's replacement of its own move into a graveyard, from anywhere, as Darksteel
/// Colossus says: "If Darksteel Colossus would be put into a graveyard from anywhere, reveal
/// Darksteel Colossus and shuffle it into its owner's library instead." Discarded from a hand
/// or sacrificed from the battlefield, it ends in its owner's library, one card larger, and in
/// no graveyard.
pub const SELF_SHUFFLE: &[Scenario] = &[
    Scenario::new("Darksteel Colossus discarded is shuffled into its owner's library")
        .interaction(&[names::MIND_TWIST])
        .battlefield(P0, &[names::SWAMP; 2])
        .hand(P0, &[names::MIND_TWIST])
        .hand(P1, &[COLOSSUS])
        .library(P1, &[names::ISLAND; 3])
        .actions(&[
            ME.casts(names::MIND_TWIST),
            ME.x(1),
            ME.targets_player(THEM),
            Resolve,
            THEM.has(Zone::Library, COLOSSUS, 1),
            THEM.has_cards(Zone::Library, 4),
            THEM.has_cards(Zone::Graveyard, 0),
            THEM.has_cards(Zone::Hand, 0),
        ]),
    Scenario::new("Darksteel Colossus sacrificed is shuffled into its owner's library")
        .interaction(&[names::CRUEL_EDICT])
        .battlefield(P0, &[names::SWAMP; 2])
        .hand(P0, &[names::CRUEL_EDICT])
        .battlefield(P1, &[COLOSSUS])
        .library(P1, &[names::ISLAND; 3])
        .actions(&[
            ME.casts(names::CRUEL_EDICT),
            Resolve,
            THEM.has(Zone::Library, COLOSSUS, 1),
            THEM.has_cards(Zone::Library, 4),
            THEM.has_cards(Zone::Graveyard, 0),
            THEM.controls(COLOSSUS, 0),
        ]),
];
