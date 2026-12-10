//! Venturing into Undercity (CR 309 and CR 701.49): a dungeon comes into the command zone
//! with its owner's venture marker on its topmost room, each room's ability triggers as the
//! marker moves into it, and a dungeon whose marker is on its bottommost room leaves the game,
//! completed, once that room's ability has left the stack.
//!
//! The test dungeon has the subtype Undercity and four rooms: "Entrance" (you gain 1 life),
//! which leads to "Left" (2 life) and "Right" (3 life), both of which lead to "Exit" (4 life),
//! the bottommost. A test sorcery says "Venture into Undercity", another "You take the
//! initiative", and a test instant "Counter target activated or triggered ability".

use vellum_card::designations::THE_INITIATIVE;
use vellum_card::effect::build::{
    counter, gain_life, take_initiative, target, venture, venture_into_undercity, you,
};
use vellum_card::{PlayerDesignation, Room, Subtype, Subtypes};

use super::LAND;
use super::cast::{BEAR, Game, cast};
use crate::facade::card::{Ability, CardDef, Face, Purpose, TargetSpec, Trigger, Types};
use crate::facade::decision::Opt;
use crate::facade::ids::Seat;
use crate::facade::state::{State, Zone};
use crate::facade::table::Capability;
use crate::facade::{CardTable, Choice, Decklist, Profile};
use vellum_kernel::DungeonPlace;

/// A dungeon of four rooms, each gaining its owner a different amount of life.
static DUNGEON: CardDef = vellum_card::definition::card(
    "Test Undercity",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::DUNGEON)
        .subtypes(Subtypes::of(&[Subtype::Undercity]))
        .abilities(&[
            Ability::room(&Trigger::room(&Room::new("Entrance", &["Left", "Right"])))
                .effect(&gain_life(you(), 1)),
            Ability::room(&Trigger::room(&Room::new("Left", &["Exit"])))
                .effect(&gain_life(you(), 2)),
            Ability::room(&Trigger::room(&Room::new("Right", &["Exit"])))
                .effect(&gain_life(you(), 3)),
            Ability::room(&Trigger::room(&Room::new("Exit", &[]))).effect(&gain_life(you(), 4)),
        ])],
);

/// "Venture into Undercity", for no mana.
static VENTURE: CardDef = vellum_card::definition::card(
    "Test Venture",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&venture_into_undercity(you()))])],
)
.creating(&[&DUNGEON]);

/// "You take the initiative", for no mana. The initiative's abilities venture into
/// Undercity, so the card lists the dungeon beside the designation.
static INITIATIVE: CardDef = vellum_card::definition::card(
    "Test Initiative",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&take_initiative(you()))])],
)
.creating(&[&THE_INITIATIVE, &DUNGEON]);

/// "Counter target activated or triggered ability", for no mana.
static STIFLE: CardDef = vellum_card::definition::card(
    "Test Stifle",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::ability())
            .effect(&counter(target()))])],
);

static TEST_DUNGEON_FACES: &[Face] = &[Face::EMPTY
    .cost(vellum_card::ManaCost::NONE)
    .types(Types::DUNGEON)
    .abilities(&[
        Ability::room(&Trigger::room(&Room::new("Only Room", &[]))).effect(&gain_life(you(), 1))
    ])];
static FIRST_DUNGEON: CardDef =
    vellum_card::definition::card("First Test Dungeon", TEST_DUNGEON_FACES);
static SECOND_DUNGEON: CardDef =
    vellum_card::definition::card("Second Test Dungeon", TEST_DUNGEON_FACES);

static GENERIC_VENTURE: CardDef = vellum_card::definition::card(
    "Test Generic Venture",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&venture(you()))])],
)
.creating(&[&DUNGEON, &FIRST_DUNGEON, &SECOND_DUNGEON]);

static CHECK_DUNGEON: CardDef = vellum_card::definition::card(
    "Test Named Dungeon",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[
            Ability::spell().effect(&vellum_card::effect::build::if_then(
                vellum_card::Condition::CompletedDungeonNamed(you(), SECOND_DUNGEON.name),
                &gain_life(you(), 5),
            )),
        ])],
);

static UNLESS_SACRIFICE: CardDef = vellum_card::definition::card(
    "Test Unless Sacrifice",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(
            &[Ability::spell().effect(&vellum_card::effect::build::unless(
                &gain_life(you(), 3),
                you(),
                vellum_card::Cost::of_parts(&[vellum_card::CostPart::sacrifice(
                    vellum_card::effect::build::creature(),
                )]),
            ))],
        )],
);

static ARTIFACT_CREATURE: CardDef = vellum_card::definition::card(
    "Test Artifact Creature",
    &[Face {
        types: Types::ARTIFACT.union(Types::CREATURE),
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static SACRIFICE_ONE_OF_EACH: CardDef = vellum_card::definition::card(
    "Test Sacrifice One of Each",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(
            &vellum_card::effect::build::sacrifice_one_of_each_type(
                you(),
                Types::ARTIFACT.union(Types::CREATURE).union(Types::LAND),
            ),
        )])],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &BEAR,
    &VENTURE,
    &INITIATIVE,
    &STIFLE,
    &GENERIC_VENTURE,
    &CHECK_DUNGEON,
    &UNLESS_SACRIFICE,
    &ARTIFACT_CREATURE,
    &SACRIFICE_ONE_OF_EACH,
]);
const DECK: &Decklist = &[
    (30, LAND.name),
    (6, BEAR.name),
    (8, VENTURE.name),
    (1, INITIATIVE.name),
    (2, STIFLE.name),
    (2, GENERIC_VENTURE.name),
    (2, CHECK_DUNGEON.name),
    (2, UNLESS_SACRIFICE.name),
    (2, ARTIFACT_CREATURE.name),
    (2, SACRIFICE_ONE_OF_EACH.name),
];

/// A game of test decks in the starting player's precombat main phase. Each player holds a
/// land they never play, so each of their main phases asks them something.
fn game() -> Game {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    for player in [g.me, g.them] {
        g.give(player, LAND.name, Zone::Hand);
    }
    g
}

/// `player`'s life total.
fn life(g: &Game, player: Seat) -> i16 {
    g.s.player(player).life()
}

/// Resolves everything waiting and on the stack, answering a choice of room with `room`
/// and anything else with its first option.
fn resolve_all(g: &mut Game, room: Option<u8>) {
    while !g.s.stack().is_empty() || !g.s.triggers().is_empty() {
        let d = g.decide();
        match room {
            Some(room) if d.prompt.purpose == Purpose::Room => g.pick(Opt::Number(room)),
            _ => g.choose(Choice(0)),
        }
    }
}

/// `player` casts `card` in their own main phase with nothing else going on, and it and what
/// it triggers resolve, a choice of room answered with `room`.
fn cast_now(g: &mut Game, player: Seat, card: &CardDef, room: Option<u8>) {
    g.main(player);
    let slot = g.give(player, card.name, Zone::Hand);
    g.pick(cast(slot));
    resolve_all(g, room);
}

/// Passes until the venture on the stack has resolved and the ability of the room it moved
/// into is on the stack. A player who could only pass gets no priority, so the venturer
/// must hold something they could cast in answer.
fn until_a_room_ability_is_on_the_stack(g: &mut Game) {
    loop {
        g.decide();
        if !g.s.stack().is_empty() && g.s.stack().iter().all(|e| e.spell().is_none()) {
            return;
        }
        g.choose(Choice(0));
    }
}

#[test]
fn a_first_venture_brings_in_the_dungeon_on_its_topmost_room_which_triggers() {
    let mut g = game();
    assert!(g.t.can(Capability::Dungeons));
    let me = g.me;
    assert_eq!(g.s.dungeon_place(me).dungeon(), 0);
    let before = life(&g, me);
    cast_now(&mut g, me, &VENTURE, None);
    let place = g.s.dungeon_place(me);
    assert_ne!(place.dungeon(), 0, "the dungeon is in the command zone");
    assert_eq!(place.room(), 0, "on its topmost room");
    assert_eq!(life(&g, me), before + 1, "the room's ability resolved");
    assert_eq!(g.s.dungeon_place(g.them).dungeon(), 0);
}

#[test]
fn a_room_that_leads_to_two_asks_which_to_move_into() {
    let mut g = game();
    let me = g.me;
    cast_now(&mut g, me, &VENTURE, None);
    g.main(me);
    let slot = g.give(me, VENTURE.name, Zone::Hand);
    g.pick(cast(slot));
    let before = life(&g, me);
    let mut asked = None;
    while !g.s.stack().is_empty() || !g.s.triggers().is_empty() {
        let d = g.decide();
        if d.prompt.purpose == Purpose::Room {
            let options: Vec<_> = (0..d.len())
                .filter_map(|i| d.candidates.option(Choice(i as u16)))
                .collect();
            asked = Some((d.player, options));
            g.pick(Opt::Number(2));
        } else {
            g.choose(Choice(0));
        }
    }
    assert_eq!(
        asked,
        Some((me, vec![Opt::Number(1), Opt::Number(2)])),
        "the venturer chooses between the two rooms the entrance leads to"
    );
    assert_eq!(g.s.dungeon_place(me).room(), 2);
    assert_eq!(life(&g, me), before + 3, "the room chosen triggers");
}

#[test]
fn the_bottommost_room_completes_the_dungeon_once_its_ability_has_left_the_stack() {
    let mut g = game();
    let me = g.me;
    for _ in 0..2 {
        cast_now(&mut g, me, &VENTURE, Some(1));
    }
    g.main(me);
    let venture = g.give(me, VENTURE.name, Zone::Hand);
    // An instant that could answer the exit's ability, so that its controller gets priority
    // while the ability is on the stack.
    g.give(me, STIFLE.name, Zone::Hand);
    g.pick(cast(venture));
    until_a_room_ability_is_on_the_stack(&mut g);
    let place = g.s.dungeon_place(me);
    assert_eq!(place.room(), 3, "the marker is on the exit");
    assert_ne!(
        place.dungeon(),
        0,
        "the dungeon stays while the exit's ability is on the stack"
    );
    resolve_all(&mut g, None);
    let place = g.s.dungeon_place(me);
    assert_eq!(place.dungeon(), 0, "the dungeon has left the game");
    assert_eq!(place.completed(), 1, "completed");
    let before = life(&g, me);
    cast_now(&mut g, me, &VENTURE, Some(1));
    let place = g.s.dungeon_place(me);
    assert_ne!(
        place.dungeon(),
        0,
        "the next venture brings a dungeon in again"
    );
    assert_eq!((place.room(), place.completed()), (0, 1));
    assert_eq!(life(&g, me), before + 1);
}

#[test]
fn taking_the_initiative_ventures_and_so_does_its_holders_upkeep() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    cast_now(&mut g, me, &INITIATIVE, None);
    assert_eq!(g.s.holder(PlayerDesignation::Initiative), Some(me));
    assert_eq!(g.s.dungeon_place(me).room(), 0, "taking it ventures");
    assert_ne!(g.s.dungeon_place(me).dungeon(), 0);
    // The opponent's upkeep is not the holder's; the holder's next upkeep ventures again.
    while g.s.turn().active() == me {
        g.decide();
        g.choose(Choice(0));
    }
    while g.s.turn().active() == them {
        g.decide();
        g.choose(Choice(0));
    }
    assert_eq!(g.s.dungeon_place(them).dungeon(), 0);
    let before = life(&g, me);
    while g.s.dungeon_place(me).room() == 0 || !g.s.stack().is_empty() {
        g.decide();
        g.choose(Choice(0));
    }
    assert_eq!(g.s.turn().active(), me);
    assert_eq!(
        g.s.dungeon_place(me).room(),
        1,
        "the upkeep's venture took the first room"
    );
    resolve_all(&mut g, None);
    assert_eq!(life(&g, me), before + 2);
}

#[test]
fn a_countered_room_ability_leaves_the_marker_where_it_moved() {
    let mut g = game();
    let me = g.me;
    g.main(me);
    let venture = g.give(me, VENTURE.name, Zone::Hand);
    let stifle = g.give(me, STIFLE.name, Zone::Hand);
    g.pick(cast(venture));
    until_a_room_ability_is_on_the_stack(&mut g);
    assert_eq!(g.s.dungeon_place(me).room(), 0);
    let before = life(&g, me);
    g.pick(cast(stifle));
    resolve_all(&mut g, None);
    assert_eq!(life(&g, me), before, "the entrance's ability was countered");
    let place = g.s.dungeon_place(me);
    assert_ne!(place.dungeon(), 0, "the dungeon stays");
    assert_eq!(place.room(), 0, "the marker stays in the entrance");
    cast_now(&mut g, me, &VENTURE, Some(1));
    assert_eq!(
        g.s.dungeon_place(me).room(),
        1,
        "the next venture moves on from it"
    );
}

/// A game with no dungeon card has no dungeon to venture into and writes no place, and the
/// state is the size the `PlayerMarks` store left it.
#[test]
fn a_game_without_a_dungeon_writes_no_place() {
    static PLAIN: CardTable = CardTable::new(&[&LAND, &BEAR]);
    assert_eq!(size_of::<State>(), 20_472);
    let g = Game::with(&PLAIN, &[(30, LAND.name), (10, BEAR.name)], Profile::EXACT);
    assert!(!g.t.can(Capability::Dungeons));
    assert_eq!(g.s.dungeon_place(g.me), DungeonPlace::default());
}

#[test]
fn generic_venture_offers_only_unrestricted_dungeons_and_records_the_chosen_completion() {
    let mut g = game();
    let me = g.me;
    g.main(me);
    let slot = g.give(me, GENERIC_VENTURE.name, Zone::Hand);
    let first = g.t.dungeon_named(FIRST_DUNGEON.name).unwrap();
    let second = g.t.dungeon_named(SECOND_DUNGEON.name).unwrap();
    let undercity = g.t.dungeon_named(DUNGEON.name).unwrap();
    // The named test sees completion, not just the presence of the dungeon in the table.
    let before = life(&g, me);
    g.pick(cast(slot));
    loop {
        let d = g.decide();
        if d.prompt.purpose == Purpose::Dungeon {
            assert_eq!(d.len(), 2);
            g.pick(Opt::Number(second));
            break;
        }
        g.choose(Choice(0));
    }
    resolve_all(&mut g, None);
    let place = g.s.dungeon_place(me);
    assert_eq!(place.dungeon(), 0);
    assert_eq!(place.completed(), 1);
    assert!(place.has_completed(second));
    assert!(!place.has_completed(first));
    assert!(!place.has_completed(undercity));
    cast_now(&mut g, me, &CHECK_DUNGEON, None);
    assert_eq!(life(&g, me), before + 6);
}

#[test]
fn unless_sacrifice_only_offers_payment_for_a_controlled_matching_permanent() {
    let mut g = game();
    let me = g.me;
    let them = g.them;
    let before = life(&g, me);
    let _ = g.give(them, BEAR.name, Zone::Battlefield);
    cast_now(&mut g, me, &UNLESS_SACRIFICE, None);
    assert_eq!(life(&g, me), before + 3);

    g.main(me);
    let bear = g.give(me, BEAR.name, Zone::Battlefield);
    let spell = g.give(me, UNLESS_SACRIFICE.name, Zone::Hand);
    g.pick(cast(spell));
    while !g.s.stack().is_empty() {
        let d = g.decide();
        if d.prompt.purpose == Purpose::UnlessPays {
            g.pick(Opt::Yes);
        } else {
            g.choose(Choice(0));
        }
    }
    assert!(g.s.permanent_at(bear).is_none());
    assert_eq!(life(&g, me), before + 3);
}

#[test]
fn a_sacrifice_of_each_type_uses_different_permanents() {
    for has_creature in [false, true] {
        let mut g = game();
        let me = g.me;
        let artifact = g.give(me, ARTIFACT_CREATURE.name, Zone::Battlefield);
        let land = g.give(me, LAND.name, Zone::Battlefield);
        let creature = has_creature.then(|| g.give(me, BEAR.name, Zone::Battlefield));
        cast_now(&mut g, me, &SACRIFICE_ONE_OF_EACH, None);
        for sacrificed in [Some(artifact), Some(land), creature].into_iter().flatten() {
            assert!(g.s.permanent_at(sacrificed).is_none());
        }
    }
}
