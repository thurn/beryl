//! Choosing a permanent for each category before sacrificing the rest together.

use vellum_card::effect::build::{gain_life, keep_by_type_sacrifice_rest, you};
use vellum_card::{
    Ability, CardDef, Cost, Face, Filter, ObjectAbility, Players, Purpose, Subject, Trigger,
    TriggerEvent, Types,
};

use super::LAND;
use super::cast::Game;
use crate::facade::ids::{Seat, Slot};
use crate::facade::state::Zone;
use crate::facade::{CardTable, DecisionKind, Decklist, Opt, Profile};

const CATEGORIES: &[Types] = &[
    Types::ARTIFACT,
    Types::CREATURE,
    Types::ENCHANTMENT,
    Types::PLANESWALKER,
];
const NONLAND: Filter = Filter::Not(&Filter::Types(Types::LAND));
const DIES: Trigger = Trigger::of(TriggerEvent::Dies, Subject::A(Filter::Any)).batched();

static WATCHER: CardDef = vellum_card::definition::card(
    "Test Enchantment",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[
            Ability::activated(Cost::NONE).effect(&keep_by_type_sacrifice_rest(
                Players::EachPlayer,
                NONLAND,
                CATEGORIES,
            )),
            Ability::triggered(&DIES).effect(&gain_life(you(), 1)),
        ])],
);
static RELIC: CardDef = vellum_card::definition::card(
    "Test Relic",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ARTIFACT)],
);
static MACHINE: CardDef = vellum_card::definition::card(
    "Test Machine",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ARTIFACT.union(Types::CREATURE))
        .power_toughness(2, 2)],
);
static ANIMATED_LAND: CardDef = vellum_card::definition::card(
    "Test Animated Land",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE.union(Types::LAND))
        .power_toughness(2, 2)],
);
static ARTIFACT_LAND: CardDef = vellum_card::definition::card(
    "Test Artifact Land",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ARTIFACT.union(Types::LAND))],
);
static BEAR: CardDef = vellum_card::definition::card(
    "Test Bear",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(2, 2)],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &WATCHER,
    &RELIC,
    &MACHINE,
    &ANIMATED_LAND,
    &ARTIFACT_LAND,
    &BEAR,
]);
const DECK: &Decklist = &[
    (30, LAND.name),
    (1, WATCHER.name),
    (1, RELIC.name),
    (2, MACHINE.name),
    (1, ANIMATED_LAND.name),
    (1, ARTIFACT_LAND.name),
    (1, BEAR.name),
];

fn choose(game: &mut Game, player: Seat, category: Types, expected: [Slot; 2], kept: Slot) {
    let decision = game.current();
    assert_eq!(
        (
            decision.player,
            decision.kind,
            decision.prompt.purpose,
            decision.prompt.count,
            decision.prompt.most
        ),
        (
            player,
            DecisionKind::ChooseObject,
            Purpose::KeepByType,
            category.0,
            1
        ),
    );
    let mut offered: Vec<_> = decision.object_candidates().collect();
    offered.sort_unstable();
    let mut expected = expected;
    expected.sort_unstable();
    assert_eq!(offered, expected);
    game.pick_object(kept);
}

#[test]
fn keep_by_type_allows_one_permanent_in_two_categories_and_sacrifices_together() {
    for same_in_both in [true, false] {
        let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
        let (me, them) = (game.me, game.them);
        let watcher = game.give(me, WATCHER.name, Zone::Battlefield);
        let mine = game.give(me, MACHINE.name, Zone::Battlefield);
        let relic = game.give(me, RELIC.name, Zone::Battlefield);
        let bear = game.give(me, BEAR.name, Zone::Battlefield);
        let theirs = game.give(them, MACHINE.name, Zone::Battlefield);
        let their_relic = game.give(them, RELIC.name, Zone::Battlefield);
        let their_bear = game.give(them, BEAR.name, Zone::Battlefield);
        let artifact_land = game.give(them, ARTIFACT_LAND.name, Zone::Battlefield);
        let animated_land = game.give(them, ANIMATED_LAND.name, Zone::Battlefield);
        let land = game.give(them, LAND.name, Zone::Battlefield);
        game.pick(Opt::Activate {
            slot: watcher,
            ability: ObjectAbility::own(0),
        });
        game.pass_both();

        choose(&mut game, me, Types::ARTIFACT, [mine, relic], mine);
        choose(&mut game, me, Types::CREATURE, [mine, bear], mine);
        assert_eq!(game.s.object(bear).zone(), Zone::Battlefield);
        choose(
            &mut game,
            them,
            Types::ARTIFACT,
            [theirs, their_relic],
            theirs,
        );
        assert_eq!(game.s.object(bear).zone(), Zone::Battlefield);
        let keep_as_creature = if same_in_both { theirs } else { their_bear };
        choose(
            &mut game,
            them,
            Types::CREATURE,
            [theirs, their_bear],
            keep_as_creature,
        );

        for slot in [mine, theirs, watcher, artifact_land, animated_land, land] {
            assert_eq!(game.s.object(slot).zone(), Zone::Battlefield);
        }
        for slot in [bear, relic, their_relic] {
            assert_eq!(game.s.object(slot).zone(), Zone::Graveyard);
        }
        let expected = if same_in_both {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        };
        assert_eq!(game.s.object(their_bear).zone(), expected);
        // The enchantment is the only choice of its type. Categories with no eligible
        // permanent are skipped, and all deaths together give one trigger across both seats.
        assert_eq!(game.s.stack().len(), 1);
        game.pass_both();
        assert_eq!(game.s.player(me).life(), 21);
    }
}

#[test]
fn keep_by_type_can_distinguish_an_already_kept_copy_from_an_identical_permanent() {
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    let (me, them) = (game.me, game.them);
    let watcher = game.give(me, WATCHER.name, Zone::Battlefield);
    let first = game.give(them, MACHINE.name, Zone::Battlefield);
    let second = game.give(them, MACHINE.name, Zone::Battlefield);
    game.pick(Opt::Activate {
        slot: watcher,
        ability: ObjectAbility::own(0),
    });
    game.pass_both();

    // The artifact choice can collapse these into one answer. The creature choice changes
    // how many permanents survive, so the two copies have to be offered separately.
    choose(
        &mut game,
        them,
        Types::CREATURE,
        [first, second],
        first.max(second),
    );
    assert_eq!(game.s.object(first).zone(), Zone::Battlefield);
    assert_eq!(game.s.object(second).zone(), Zone::Battlefield);
}
