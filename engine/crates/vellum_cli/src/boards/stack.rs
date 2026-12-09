//! Boards that cast spells and abilities, and pay for them.

use vellum_card_names::names::{
    AANGS_ICEBERG, ABHORRENT_OCULUS, CHROMATIC_STAR, CHROME_MOX, COUNTERSPELL, CURRENCY_CONVERTER,
    DAMN, DARK_RITUAL, ELITE_SPELLBINDER, FABLE_OF_THE_MIRROR_BREAKER, FIRE_MAGIC, FLAME_OF_ANOR,
    FLUSTERSTORM, ISLAND, JACE_THE_MIND_SCULPTOR, JACE_VRYNS_PRODIGY, JACE_WIELDER_OF_MYSTERIES,
    LEONIN_SCIMITAR, MALCOLM_ALLURING_SCOUNDREL, MANA_CRYPT, MANA_TITHE, MANAMORPHOSE, MOUNTAIN,
    NIGHTS_WHISPER, NO_MORE_LIES, OUST, PLAINS, PORTABLE_HOLE, REPRIEVE, SHATTERING_SPREE,
    SINK_INTO_STUPOR, SNAPCASTER_MAGE, SPARAS_HEADQUARTERS, SPHINX_OF_FALSE_CONCLUSIONS,
    STAFF_OF_THE_STORYTELLER, STIFLE, STOCK_UP, SUBTLETY, SWAMP, SWIFT_RECONFIGURATION,
    TEFERI_HERO_OF_DOMINARIA, TEFERI_TIME_RAVELER, TENDRILS_OF_AGONY, THE_WANDERING_EMPEROR,
    THIEVING_SKYDIVER, THIRST_FOR_DISCOVERY, THUNDERTRAP_TRAINER, TORMODS_CRYPT, TRINKET_MAGE,
    TUNDRA, UNDERGROUND_SEA, VOLCANIC_ISLAND, WRATH_OF_THE_SKIES,
};
use vellum_engine::{DecisionKind, TurnStep};
use vellum_scenario::{Action, P0, P1, Permanent, Pick, Scenario};

use super::shorthand::{ISLAND_, LANDS, PLAINS_, cast_with_option, choose, play_land};
use super::tables::converter;

/// Spell copies enter one at a time. Leave the last two targets for the fixture's player,
/// with the original spell and the trigger resolving beneath the copies already made.
const fn storm_actions<const N: usize>(spells: &[&'static str]) -> [Action; N] {
    let mut actions = [Action::Resolve; N];
    let cast = spells.len() * 2;
    assert!(N == cast + 1 + spells.len());
    let mut i = 0;
    while i < spells.len() {
        actions[i * 2] = Action::cast(P0, spells[i]);
        i += 1;
    }
    let target = Action::answer(P0, DecisionKind::Target, Pick::Player { player: P1 });
    actions[cast] = Action::cast(P0, TENDRILS_OF_AGONY);
    actions[cast + 1] = target;
    i = cast + 3;
    while i < N {
        actions[i] = target;
        i += 1;
    }
    actions
}

const STORM_NINE_HAND: [&str; 10] = {
    let mut hand = [TORMODS_CRYPT; 10];
    hand[9] = TENDRILS_OF_AGONY;
    hand
};

// Each ritual pays for a draw of the next pair. The hand stays small while
// thirty spells are cast in one turn.
const STORM_THIRTY_CASTS: [&str; 30] = {
    let mut spells = [DARK_RITUAL; 30];
    let mut i = 1;
    while i < spells.len() {
        spells[i] = NIGHTS_WHISPER;
        i += 2;
    }
    spells
};

const STORM_THIRTY_LIBRARY: [&str; 31] = {
    let mut library = [SWAMP; 31];
    let mut i = 2;
    while i < STORM_THIRTY_CASTS.len() {
        library[i - 2] = STORM_THIRTY_CASTS[i];
        i += 1;
    }
    library
};

const fn replicate_board(name: &'static str) -> Scenario {
    Scenario::new(name)
        .at(3, P0, TurnStep::PrecombatMain)
        .battlefield(P0, &[MOUNTAIN; 6])
        .hand(P0, &[SHATTERING_SPREE, MOUNTAIN])
        .library(P0, LANDS)
        .battlefield(P1, &[ISLAND, MANA_CRYPT, TORMODS_CRYPT])
        .hand(P1, &[STIFLE])
        .library(P1, LANDS)
}

/// Boards that cast spells and abilities, and pay for them.
pub(super) const STACK: &[Scenario] = &[
    Scenario::new("choice-costed-mode")
        .at(3, P0, TurnStep::PrecombatMain)
        .battlefield(P0, &[MOUNTAIN, ISLAND, ISLAND, ISLAND, ISLAND, ISLAND])
        .hand(P0, &[FIRE_MAGIC])
        .library(P0, LANDS)
        .battlefield(P1, &[SNAPCASTER_MAGE])
        .library(P1, LANDS)
        .actions(&[Action::cast(P0, FIRE_MAGIC)]),
    Scenario::new("choice-optional-mode")
        .at(3, P0, TurnStep::PrecombatMain)
        .battlefield(P0, &[MOUNTAIN, ISLAND, PLAINS, SNAPCASTER_MAGE])
        .hand(P0, &[FLAME_OF_ANOR])
        .library(P0, LANDS)
        .battlefield(P1, &[MANA_CRYPT])
        .library(P1, LANDS)
        .actions(&[Action::cast(P0, FLAME_OF_ANOR)]),
    replicate_board("choice-replicate").actions(&[Action::cast(P0, SHATTERING_SPREE)]),
    replicate_board("stack-replicate").actions(&[
        Action::cast(P0, SHATTERING_SPREE),
        Action::answer(P0, DecisionKind::Mode, Pick::Number { n: 1 }),
        choose(P0, DecisionKind::Target, MANA_CRYPT),
    ]),
    Scenario::new("choice-energy-payment")
        .at(3, P0, TurnStep::PrecombatMain)
        .battlefield(P0, &[PLAINS; 4])
        .hand(P0, &[WRATH_OF_THE_SKIES, PLAINS])
        .library(P0, LANDS)
        .battlefield(P1, &[ISLAND, MANA_CRYPT])
        .library(P1, LANDS)
        .actions(&[
            Action::cast(P0, WRATH_OF_THE_SKIES),
            Action::answer(P0, DecisionKind::X, Pick::Number { n: 2 }),
            Action::Resolve,
        ]),
    // An instant that can counter abilities holds each chapter on the stack for inspection.
    Scenario::new("saga-chapters")
        .at(4, P1, TurnStep::PrecombatMain)
        .permanents(P0, &[ISLAND_])
        .hand(P0, &[STIFLE])
        .library(P0, LANDS)
        .battlefield(P1, &[vellum_card_names::names::MOUNTAIN; 3])
        .hand(P1, &[FABLE_OF_THE_MIRROR_BREAKER, PLAINS])
        .library(P1, LANDS)
        .actions(&[Action::cast(P1, FABLE_OF_THE_MIRROR_BREAKER)]),
    Scenario::new("flusterstorm-retarget")
        .at(3, P0, TurnStep::PrecombatMain)
        .battlefield(P0, &[PLAINS, ISLAND, ISLAND])
        .battlefield(P1, &[SNAPCASTER_MAGE, ISLAND, ISLAND, ISLAND])
        .hand(P0, &[OUST, FLUSTERSTORM])
        .hand(P1, &[COUNTERSPELL])
        .library(P0, LANDS)
        .library(P1, LANDS)
        .actions(&[
            Action::cast(P0, OUST),
            Action::cast(P1, COUNTERSPELL),
            Action::cast(P0, FLUSTERSTORM),
            Action::answer(P0, DecisionKind::Target, Pick::Card { card: COUNTERSPELL }),
        ]),
    Scenario::new("storm-nine")
        .at(3, P0, TurnStep::PrecombatMain)
        .battlefield(P0, &[SWAMP; 4])
        .hand(P0, &STORM_NINE_HAND)
        .library(P0, LANDS)
        .library(P1, LANDS)
        .life(P1, 80)
        .actions(&storm_actions::<28>(&[TORMODS_CRYPT; 9])),
    Scenario::new("storm-thirty")
        .at(3, P0, TurnStep::PrecombatMain)
        .battlefield(P0, &[SWAMP; 19])
        .hand(P0, &[DARK_RITUAL, NIGHTS_WHISPER, TENDRILS_OF_AGONY])
        .library(P0, &STORM_THIRTY_LIBRARY)
        .library(P1, LANDS)
        .life(P0, 50)
        .life(P1, 80)
        .actions(&storm_actions::<91>(&STORM_THIRTY_CASTS)),
    // The opponent flashes in Snapcaster Mage, aiming its trigger at No More Lies.
    Scenario::new("stack-trigger")
        .at(4, P1, TurnStep::PrecombatMain)
        .permanents(P0, &[ISLAND_, ISLAND_, PLAINS_])
        .hand(P0, &[THIRST_FOR_DISCOVERY, REPRIEVE])
        .library(P0, LANDS)
        .permanents(P1, &[ISLAND_, ISLAND_, PLAINS_, PLAINS_])
        .hand(P1, &[SNAPCASTER_MAGE])
        .graveyard(P1, &[NO_MORE_LIES, STOCK_UP])
        .library(P1, LANDS)
        .actions(&[
            Action::cast(P1, SNAPCASTER_MAGE),
            choose(P1, DecisionKind::Target, NO_MORE_LIES),
        ]),
    // The opponent casts Stock Up and the human answers with Reprieve, which returns it to the
    // opponent's hand and draws a card.
    Scenario::new("stack-bounce")
        .at(4, P1, TurnStep::PrecombatMain)
        .permanents(P0, &[ISLAND_, ISLAND_, PLAINS_])
        .hand(P0, &[REPRIEVE])
        .library(P0, LANDS)
        .permanents(P1, &[ISLAND_, ISLAND_, PLAINS_, PLAINS_])
        .hand(P1, &[STOCK_UP])
        .library(P1, LANDS)
        .actions(&[
            Action::cast(P1, STOCK_UP),
            Action::cast(P0, REPRIEVE),
            choose(P0, DecisionKind::Target, STOCK_UP),
        ]),
    // No More Lies exiles the human's Jace, Wielder of Mysteries, who declines to pay; in the
    // opponent's turn the human holds Counterspell over their Stock Up.
    Scenario::new("stack-counter")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[
                ISLAND_, ISLAND_, ISLAND_, ISLAND_, ISLAND_, ISLAND_, PLAINS_, PLAINS_,
            ],
        )
        .hand(P0, &[JACE_WIELDER_OF_MYSTERIES, COUNTERSPELL])
        .library(P0, LANDS)
        .permanents(P1, &[ISLAND_, ISLAND_, PLAINS_, PLAINS_])
        .hand(P1, &[NO_MORE_LIES, STOCK_UP])
        .library(P1, LANDS)
        .actions(&[
            Action::cast(P0, JACE_WIELDER_OF_MYSTERIES),
            Action::cast(P1, NO_MORE_LIES),
            Action::answer(P0, DecisionKind::YesNo, Pick::No),
            Action::cast(P1, STOCK_UP),
        ]),
    // Thieving Skydiver cast with kicker from a full hand, its X yet to choose, with
    // artifacts to steal.
    Scenario::new("cast-kicker")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(P0, &[ISLAND_, ISLAND_, ISLAND_, PLAINS_, PLAINS_])
        .hand(
            P0,
            &[
                THE_WANDERING_EMPEROR,
                OUST,
                SPARAS_HEADQUARTERS,
                PLAINS,
                THIEVING_SKYDIVER,
                COUNTERSPELL,
                MALCOLM_ALLURING_SCOUNDREL,
                ISLAND,
            ],
        )
        .library(P0, LANDS)
        .permanents(
            P1,
            &[
                Permanent::new(MANA_CRYPT),
                Permanent::new(STAFF_OF_THE_STORYTELLER),
                ISLAND_,
                PLAINS_,
            ],
        )
        .library(P1, LANDS)
        .actions(&[cast_with_option(P0, THIEVING_SKYDIVER)]),
    // Subtlety cast with evoke, the blue card to exile from the hand yet to choose; it could be
    // cast for its mana too.
    Scenario::new("cast-evoke")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(P0, &[ISLAND_, ISLAND_, PLAINS_, PLAINS_])
        .hand(P0, &[SUBTLETY, COUNTERSPELL, JACE_VRYNS_PRODIGY, PLAINS])
        .library(P0, LANDS)
        .permanents(P1, &[ISLAND_, PLAINS_])
        .library(P1, LANDS)
        .actions(&[cast_with_option(P0, SUBTLETY)]),
    // Teferi denies an instant during upkeep; a creature without flash has its own timing limit.
    Scenario::new("teferi-timing")
        .at(3, P0, TurnStep::Upkeep)
        .permanents(P0, &[ISLAND_, ISLAND_, ISLAND_])
        .hand(P0, &[THIRST_FOR_DISCOVERY, THUNDERTRAP_TRAINER])
        .library(P0, LANDS)
        .permanents(P1, &[Permanent::new(TEFERI_TIME_RAVELER)])
        .library(P1, LANDS),
    // Portable Hole takes the opponent's Snapcaster Mage, beside a tapped land, an untapped
    // one and a tapped creature.
    Scenario::new("exiled-beneath")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[
                Permanent::new(TRINKET_MAGE).tapped(),
                PLAINS_,
                ISLAND_,
                ISLAND_,
            ],
        )
        .hand(P0, &[PORTABLE_HOLE, ISLAND])
        .library(P0, LANDS)
        .permanents(P1, &[Permanent::new(SNAPCASTER_MAGE), ISLAND_, PLAINS_])
        .library(P1, LANDS)
        .actions(&[Action::cast(P0, PORTABLE_HOLE)]),
    // Swift Reconfiguration on the opponent's Sphinx of False Conclusions, beside the human's
    // Teferi, Hero of Dominaria with two loyalty abilities to offer.
    Scenario::new("attached-across")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[
                Permanent::new(TRINKET_MAGE),
                Permanent::new(TEFERI_HERO_OF_DOMINARIA),
                PLAINS_,
                ISLAND_,
            ],
        )
        .hand(P0, &[SWIFT_RECONFIGURATION, ISLAND])
        .library(P0, LANDS)
        .permanents(
            P1,
            &[
                Permanent::new(SPHINX_OF_FALSE_CONCLUSIONS),
                PLAINS_,
                ISLAND_,
            ],
        )
        .library(P1, LANDS)
        .actions(&[
            Action::cast(P0, SWIFT_RECONFIGURATION),
            choose(P0, DecisionKind::Target, SPHINX_OF_FALSE_CONCLUSIONS),
        ]),
    // The opponent's Elite Spellbinder exiles the human's Teferi, Time Raveler; Sink into
    // Stupor returns the Spellbinder to their hand, and the human may cast Teferi from exile.
    Scenario::new("exile-cast")
        .at(4, P1, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[
                ISLAND_,
                ISLAND_,
                ISLAND_,
                PLAINS_,
                PLAINS_,
                Permanent::new(TUNDRA),
            ],
        )
        .hand(P0, &[TEFERI_TIME_RAVELER, SINK_INTO_STUPOR, ISLAND])
        .library(P0, LANDS)
        .permanents(P1, &[PLAINS_, PLAINS_, ISLAND_, ISLAND_])
        .hand(P1, &[ELITE_SPELLBINDER, THIEVING_SKYDIVER, OUST])
        .exile(P1, &[COUNTERSPELL])
        .library(P1, LANDS)
        .actions(&[
            Action::cast(P1, ELITE_SPELLBINDER),
            Action::pass(P0),
            Action::cast(P0, SINK_INTO_STUPOR),
            Action::answer(P1, DecisionKind::YesNo, Pick::Yes),
        ]),
    // Three cards castable from exile sit at the right end of the human's hand fan alongside
    // creatures and lands on the table (tests the desktop fan and phone's rows).
    Scenario::new("exile-cast-three")
        .at(4, P1, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[
                ISLAND_,
                ISLAND_,
                ISLAND_,
                PLAINS_,
                PLAINS_,
                Permanent::new(TUNDRA),
                Permanent::new(TRINKET_MAGE),
            ],
        )
        .hand(
            P0,
            &[TEFERI_TIME_RAVELER, STOCK_UP, PORTABLE_HOLE, ISLAND, PLAINS],
        )
        .library(P0, LANDS)
        .permanents(
            P1,
            &[
                PLAINS_, PLAINS_, PLAINS_, ISLAND_, ISLAND_, ISLAND_, ISLAND_, ISLAND_, ISLAND_,
            ],
        )
        .hand(
            P1,
            &[ELITE_SPELLBINDER, ELITE_SPELLBINDER, ELITE_SPELLBINDER],
        )
        .library(P1, LANDS)
        .actions(&[
            Action::cast(P1, ELITE_SPELLBINDER),
            Action::answer(P1, DecisionKind::YesNo, Pick::Yes),
            choose(P1, DecisionKind::ChooseObject, TEFERI_TIME_RAVELER),
            Action::cast(P1, ELITE_SPELLBINDER),
            Action::answer(P1, DecisionKind::YesNo, Pick::Yes),
            choose(P1, DecisionKind::ChooseObject, STOCK_UP),
            Action::cast(P1, ELITE_SPELLBINDER),
            Action::answer(P1, DecisionKind::YesNo, Pick::Yes),
        ]),
    // Five cards in hand plus three cards castable from exile fill the phone's two-row hand.
    Scenario::new("exile-cast-two-row")
        .at(4, P1, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[
                ISLAND_,
                ISLAND_,
                ISLAND_,
                PLAINS_,
                PLAINS_,
                Permanent::new(TUNDRA),
            ],
        )
        .hand(
            P0,
            &[
                TEFERI_TIME_RAVELER,
                STOCK_UP,
                PORTABLE_HOLE,
                ISLAND,
                PLAINS,
                ISLAND,
                PLAINS,
                ISLAND,
            ],
        )
        .library(P0, LANDS)
        .permanents(
            P1,
            &[
                PLAINS_, PLAINS_, PLAINS_, ISLAND_, ISLAND_, ISLAND_, ISLAND_, ISLAND_, ISLAND_,
            ],
        )
        .hand(
            P1,
            &[ELITE_SPELLBINDER, ELITE_SPELLBINDER, ELITE_SPELLBINDER],
        )
        .library(P1, LANDS)
        .actions(&[
            Action::cast(P1, ELITE_SPELLBINDER),
            Action::answer(P1, DecisionKind::YesNo, Pick::Yes),
            choose(P1, DecisionKind::ChooseObject, TEFERI_TIME_RAVELER),
            Action::cast(P1, ELITE_SPELLBINDER),
            Action::answer(P1, DecisionKind::YesNo, Pick::Yes),
            choose(P1, DecisionKind::ChooseObject, STOCK_UP),
            Action::cast(P1, ELITE_SPELLBINDER),
            Action::answer(P1, DecisionKind::YesNo, Pick::Yes),
        ]),
    // Snapcaster Mage gives the human's Thirst for Discovery flashback: castable from the
    // graveyard, it waits in their hand fan, while Counterspell stays in the pile.
    Scenario::new("flashback")
        .at(4, P0, TurnStep::PrecombatMain)
        .permanents(P0, &[ISLAND_, ISLAND_, ISLAND_, ISLAND_, ISLAND_, PLAINS_])
        .hand(P0, &[SNAPCASTER_MAGE, ISLAND])
        .graveyard(P0, &[COUNTERSPELL, THIRST_FOR_DISCOVERY])
        .library(P0, LANDS)
        .permanents(P1, &[PLAINS_, ISLAND_])
        .graveyard(P1, &[STOCK_UP])
        .library(P1, LANDS)
        .actions(&[
            Action::cast(P0, SNAPCASTER_MAGE),
            choose(P0, DecisionKind::Target, THIRST_FOR_DISCOVERY),
        ]),
    // Counterspell can answer Mana Tithe or the human's Mana Crypt below it.
    Scenario::new("counterspell-targets")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(P0, &[ISLAND_, ISLAND_])
        .hand(P0, &[MANA_CRYPT, COUNTERSPELL])
        .library(P0, LANDS)
        .permanents(P1, &[PLAINS_])
        .hand(P1, &[MANA_TITHE])
        .library(P1, LANDS)
        .actions(&[
            Action::cast(P0, MANA_CRYPT),
            Action::cast(P1, MANA_TITHE),
            Action::cast(P0, COUNTERSPELL),
        ]),
    // Reprieve has one target and can pay the generic mana with either a land or Mana Crypt.
    Scenario::new("reprieve-target")
        .at(3, P1, TurnStep::PrecombatMain)
        .permanents(P0, &[PLAINS_, ISLAND_, Permanent::new(MANA_CRYPT)])
        .hand(P0, &[REPRIEVE])
        .library(P0, LANDS)
        .permanents(P1, &[ISLAND_, ISLAND_, PLAINS_])
        .hand(P1, &[TEFERI_TIME_RAVELER])
        .library(P1, LANDS)
        .actions(&[
            Action::cast(P1, TEFERI_TIME_RAVELER),
            Action::cast(P0, REPRIEVE),
        ]),
    // Mana Crypt pays for Currency Converter and leaves {C} floating at the human's priority;
    // a land in hand keeps it theirs.
    Scenario::new("mana-floating")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(P0, &[Permanent::new(MANA_CRYPT)])
        .hand(P0, &[CURRENCY_CONVERTER, ISLAND])
        .library(P0, LANDS)
        .permanents(P1, &[ISLAND_, PLAINS_])
        .library(P1, LANDS)
        .actions(&[Action::cast(P0, CURRENCY_CONVERTER)]),
    // The same, and the {C} left floating pays for Leonin Scimitar. The land in hand keeps
    // the human's priority once the Scimitar resolves, so that the step does not end in the
    // view that spends the pool.
    Scenario::new("mana-floating-spent")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(P0, &[Permanent::new(MANA_CRYPT)])
        .hand(P0, &[CURRENCY_CONVERTER, LEONIN_SCIMITAR, ISLAND])
        .library(P0, LANDS)
        .permanents(P1, &[ISLAND_, PLAINS_])
        .library(P1, LANDS)
        .actions(&[
            Action::cast(P0, CURRENCY_CONVERTER),
            Action::cast(P0, LEONIN_SCIMITAR),
        ]),
    // Mana Crypt leaves one colorless after paying for Currency Converter. The Swamp then
    // pays for Dark Ritual. A second Ritual in hand gives its caster something to do at priority.
    Scenario::new("mana-pool-two-colors")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(P0, &[Permanent::new(MANA_CRYPT)])
        .hand(P0, &[CURRENCY_CONVERTER, SWAMP, DARK_RITUAL, DARK_RITUAL])
        .library(P0, LANDS)
        .permanents(P1, &[ISLAND_, PLAINS_])
        .library(P1, LANDS)
        .actions(&[
            Action::cast(P0, CURRENCY_CONVERTER),
            play_land(P0, SWAMP),
            Action::cast(P0, DARK_RITUAL),
        ]),
    // The human's own main phase with a Tundra, an Island and a Plains untapped and Reprieve
    // to cast: tapping the Tundra asks which mana it adds.
    Scenario::new("mana-picker")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(P0, &[Permanent::new(TUNDRA), ISLAND_, PLAINS_])
        .hand(P0, &[REPRIEVE])
        .library(P0, LANDS)
        .permanents(P1, &[ISLAND_, PLAINS_])
        .library(P1, LANDS),
    Scenario::new("mana-options-underground-sea")
        .at(3, P0, TurnStep::PrecombatMain)
        .battlefield(P0, &[UNDERGROUND_SEA])
        .hand(P0, &[ISLAND])
        .library(P0, LANDS)
        .library(P1, LANDS),
    // The human's main phase with a Volcanic Island to tap: its two printed mana abilities
    // open the shared picker with blue and red offered, and the seat across the table
    // watches without seeing the choice.
    Scenario::new("mana-options-volcanic-island")
        .at(3, P0, TurnStep::PrecombatMain)
        .battlefield(P0, &[VOLCANIC_ISLAND])
        .hand(P0, &[ISLAND])
        .library(P0, LANDS)
        .library(P1, LANDS),
    Scenario::new("mana-wheel-sacrifice")
        .at(3, P0, TurnStep::PrecombatMain)
        .battlefield(P0, &[CHROMATIC_STAR, ISLAND])
        .hand(P0, &[ISLAND])
        .library(P0, LANDS)
        .library(P1, LANDS),
    Scenario::new("mana-wheel-linked-exile")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[Permanent::new(CHROME_MOX).exiled_with(&[MANAMORPHOSE])],
        )
        .hand(P0, &[ISLAND])
        .library(P0, LANDS)
        .library(P1, LANDS),
    // Currency Converter is asked whether to exile Thirst for Discovery's first discard; has
    // exiled both; and puts one of the two back.
    converter(
        "converter-may-exile",
        &[
            Action::cast(P0, THIRST_FOR_DISCOVERY),
            choose(P0, DecisionKind::ChooseObject, TUNDRA),
            choose(P0, DecisionKind::ChooseObject, COUNTERSPELL),
        ],
    ),
    converter(
        "converter-exiled",
        &[
            Action::cast(P0, THIRST_FOR_DISCOVERY),
            choose(P0, DecisionKind::ChooseObject, TUNDRA),
            choose(P0, DecisionKind::ChooseObject, COUNTERSPELL),
            Action::answer(P0, DecisionKind::YesNo, Pick::Yes),
            Action::answer(P0, DecisionKind::YesNo, Pick::Yes),
        ],
    ),
    converter(
        "converter-choose",
        &[
            Action::cast(P0, THIRST_FOR_DISCOVERY),
            choose(P0, DecisionKind::ChooseObject, TUNDRA),
            choose(P0, DecisionKind::ChooseObject, COUNTERSPELL),
            Action::answer(P0, DecisionKind::YesNo, Pick::Yes),
            Action::answer(P0, DecisionKind::YesNo, Pick::Yes),
            Action::activate(P0, CURRENCY_CONVERTER, 2),
        ],
    ),
    // Counterspell over a Thieving Skydiver kicked for X=1: a stack of both players' items,
    // one with an X.
    Scenario::new("stack-x")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(P0, &[ISLAND_, ISLAND_, ISLAND_, PLAINS_, PLAINS_, PLAINS_])
        .hand(P0, &[THIEVING_SKYDIVER, REPRIEVE])
        .library(P0, LANDS)
        .permanents(P1, &[Permanent::new(MANA_CRYPT), ISLAND_, ISLAND_])
        .hand(P1, &[COUNTERSPELL])
        .library(P1, LANDS)
        .actions(&[
            cast_with_option(P0, THIEVING_SKYDIVER),
            Action::answer(P0, DecisionKind::X, Pick::Number { n: 1 }),
            Action::cast(P1, COUNTERSPELL),
        ]),
    // The opponent's Damn cast for its overload cost, destroying each creature rather than a
    // target, as the human gets priority over it, holding a Counterspell.
    Scenario::new("stack-overload")
        .at(4, P1, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[
                Permanent::new(SNAPCASTER_MAGE),
                Permanent::new(TRINKET_MAGE),
                ISLAND_,
                ISLAND_,
            ],
        )
        .hand(P0, &[COUNTERSPELL])
        .library(P0, LANDS)
        .permanents(
            P1,
            &[
                Permanent::new(ELITE_SPELLBINDER),
                PLAINS_,
                PLAINS_,
                PLAINS_,
                PLAINS_,
            ],
        )
        .hand(P1, &[DAMN])
        .library(P1, LANDS)
        .actions(&[cast_with_option(P1, DAMN)]),
    // Sink into Stupor played as Soporific Springs beside three untapped lands, with Jace, the
    // Mind Sculptor the card a fourth would make castable.
    Scenario::new("pay-life")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(P0, &[ISLAND_, ISLAND_, PLAINS_])
        .hand(P0, &[SINK_INTO_STUPOR, JACE_THE_MIND_SCULPTOR])
        .library(P0, LANDS)
        .permanents(P1, &[ISLAND_, PLAINS_])
        .library(P1, LANDS)
        .actions(&[play_land(P0, SINK_INTO_STUPOR)]),
    // Staff of the Storyteller cast beside Mana Crypt, which pays it a second way, leaving a
    // mana floating; the human pays the default way, with lands.
    Scenario::new("pay-default")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(P0, &[Permanent::new(MANA_CRYPT), ISLAND_, PLAINS_])
        .hand(P0, &[STAFF_OF_THE_STORYTELLER, ISLAND])
        .library(P0, LANDS)
        .permanents(P1, &[ISLAND_, PLAINS_])
        .library(P1, LANDS)
        .actions(&[Action::cast(P0, STAFF_OF_THE_STORYTELLER)]),
    // With {C} and {B}{B}{B} floating and no untapped lands, casting Leonin Scimitar ({1})
    // offers two payment plans that tap the same permanents (none), so the session leaves
    // the prompt unheld (`ShapeBody::Candidates`) with candidate buttons.
    Scenario::new("pay-candidates")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(P0, &[Permanent::new(MANA_CRYPT)])
        .hand(
            P0,
            &[CURRENCY_CONVERTER, SWAMP, DARK_RITUAL, LEONIN_SCIMITAR],
        )
        .library(P0, LANDS)
        .permanents(P1, &[ISLAND_, PLAINS_])
        .library(P1, LANDS)
        .actions(&[
            Action::cast(P0, CURRENCY_CONVERTER),
            play_land(P0, SWAMP),
            Action::cast(P0, DARK_RITUAL),
            Action::Resolve,
            Action::cast(P0, LEONIN_SCIMITAR),
        ]),
    // With exactly six cards in the graveyard, Oculus pays its exile cost without a choice.
    Scenario::new("cast-oculus")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(P0, &[ISLAND_, ISLAND_, PLAINS_])
        .hand(P0, &[ABHORRENT_OCULUS])
        .graveyard(
            P0,
            &[PLAINS, ISLAND, OUST, REPRIEVE, COUNTERSPELL, STOCK_UP],
        )
        .library(P0, LANDS)
        .library(P1, LANDS)
        .actions(&[Action::cast(P0, ABHORRENT_OCULUS)]),
    // A seventh graveyard card leaves a live additional-cost choice after mana payment.
    Scenario::new("cast-exile-choice")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(P0, &[ISLAND_, ISLAND_, PLAINS_])
        .hand(P0, &[ABHORRENT_OCULUS])
        .graveyard(
            P0,
            &[
                PLAINS,
                ISLAND,
                OUST,
                REPRIEVE,
                COUNTERSPELL,
                STOCK_UP,
                THIRST_FOR_DISCOVERY,
            ],
        )
        .library(P0, LANDS)
        .library(P1, LANDS)
        .actions(&[
            Action::cast(P0, ABHORRENT_OCULUS),
            Action::choose(P0, DecisionKind::ChooseObject, THIRST_FOR_DISCOVERY),
        ]),
    // Aang's Iceberg's waterbend {3} with one Plains: the Staff of the Storyteller or Jace,
    // Vryn's Prodigy taps for one of it.
    Scenario::new("waterbend-tap")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[
                Permanent::new(AANGS_ICEBERG),
                Permanent::new(STAFF_OF_THE_STORYTELLER),
                Permanent::new(JACE_VRYNS_PRODIGY),
                PLAINS_,
            ],
        )
        .library(P0, LANDS)
        .permanents(P1, &[ISLAND_, PLAINS_])
        .library(P1, LANDS)
        .actions(&[Action::activate(P0, AANGS_ICEBERG, 1)]),
];
