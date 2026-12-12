//! Rolling a die ([CR 706]): the result, the row of a results table it runs, the result read
//! as an amount, a row that asks a choice, and a recorded roll replayed.
//!
//! [CR 706]: https://yawgatog.com/resources/magic-rules/#R706

use vellum_card::prelude::*;

use super::LAND;
use super::cast::Game;
use crate::facade::card::ObjectAbility;
use crate::facade::chance::{Chance, Random};
use crate::facade::ids::Slot;
use crate::facade::replacement::event::Event;
use crate::facade::state::ZoneKey;
use crate::facade::{CardTable, Choice, DecisionKind, Opt, Profile, Scratch};

/// "{0}: Roll a d20. 1—9 | You gain 1 life. 10—20 | You gain 2 life."
static TABLE: CardDef = card(
    "Test Table Roller",
    &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(1, 1)
        .abilities(&[Ability::activated(Cost::NONE).effect(&Effect::roll_d(
            20,
            &[
                row(1, 9, &[gain_life(you(), 1)]),
                row(10, 20, &[gain_life(you(), 2)]),
            ],
        ))])],
);

/// "{0}: Roll a d6. 1—3 | You gain 1 life. 4+ | You gain life equal to the result."
static OPEN_ENDED: CardDef = card(
    "Test Open Roller",
    &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(1, 1)
        .abilities(&[Ability::activated(Cost::NONE).effect(&Effect::roll_d(
            6,
            &[
                row(1, 3, &[gain_life(you(), 1)]),
                row_up(
                    4,
                    &[Effect::GainLife {
                        player: you(),
                        amount: Amount::ThatMany,
                    }],
                ),
            ],
        ))])],
);

/// "{0}: Roll a d20. You gain life equal to the result.", as Ancient Copper Dragon's Treasures
/// count it: a roll with no table, whose result the next instruction reads.
static AMOUNT: CardDef = card(
    "Test Amount Roller",
    &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(1, 1)
        .abilities(&[Ability::activated(Cost::NONE).effect(&sequence(&[
            Effect::roll_d(20, &[]),
            Effect::GainLife {
                player: you(),
                amount: Amount::ThatMany,
            },
        ]))])],
);

/// Arcane Investigator's ability at {0}: "{0}: Roll a d20. 1—9 | Draw a card. 10—20 | Look at
/// the top three cards of your library. Put one of them into your hand and the rest on the
/// bottom of your library in any order."
const SEARCH: Ability = Ability::activated(Cost::NONE).effect(&Effect::roll_d(
    20,
    &[
        row(1, 9, &[draw(you(), 1)]),
        row(10, 20, &[dig(you(), 3, Taken::Put(1), LibraryOrder::Any)]),
    ],
));

const SEARCHER_FACE: Face = Face::EMPTY
    .cost(ManaCost::NONE)
    .types(Types::CREATURE)
    .power_toughness(2, 1)
    .abilities(&[SEARCH]);

/// The searcher, with its flavor word: "Search the Room — {0}: ...".
static SEARCHER: CardDef = card(
    "Test Room Searcher",
    &[SEARCHER_FACE.flavor_words(&[FlavorWord::new(0, "Search the Room")])],
);

/// The searcher without its flavor word.
static PLAIN_SEARCHER: CardDef = card("Test Plain Searcher", &[SEARCHER_FACE]);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &TABLE,
    &OPEN_ENDED,
    &AMOUNT,
    &SEARCHER,
    &PLAIN_SEARCHER,
]);
const DECK: &[(u8, &str)] = &[
    (30, LAND.name),
    (1, TABLE.name),
    (1, OPEN_ENDED.name),
    (1, AMOUNT.name),
    (1, SEARCHER.name),
    (1, PLAIN_SEARCHER.name),
];

/// A game whose events are kept, with `name` on the battlefield and the next die rolls
/// coming up `rolls`.
fn game(name: &str, rolls: &[u8]) -> (Game, Slot) {
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    game.x = Scratch::recording();
    game.x
        .events
        .set_chance(Some(Chance::default().with_rolls(rolls)));
    let roller = game.give(game.me, name, Zone::Battlefield);
    // Three different cards on top, so that a look at three asks which to take.
    for top in [TABLE.name, OPEN_ENDED.name, AMOUNT.name] {
        if top != name {
            game.on_top(game.me, top);
        }
    }
    game.on_top(game.me, LAND.name);
    (game, roller)
}

/// Activates the roller's ability and lets it resolve.
fn roll(game: &mut Game, roller: Slot) {
    game.pick(Opt::Activate {
        slot: roller,
        ability: ObjectAbility::own(0),
    });
    game.pass_both();
}

fn hand_size(game: &Game) -> u32 {
    game.s.zone(ZoneKey::Of(game.me, Zone::Hand)).count()
}

fn life(game: &Game) -> i64 {
    vellum_kernel::Number::to_i64(game.s.player(game.me).life())
}

/// The die rolls among the events kept since the last call.
fn rolled(game: &mut Game) -> Vec<(u8, u8)> {
    game.x
        .events
        .drain()
        .filter_map(|e| match e {
            Event::DieRolled { sides, result, .. } => Some((sides, result)),
            _ => None,
        })
        .collect()
}

/// CR 706.3a: "Each one means 'If the result was in this range, [effect].'" Each end of each
/// row runs that row, and only it.
#[test]
fn each_end_of_each_row_runs_that_row() {
    for (result, gained) in [(1, 1), (9, 1), (10, 2), (20, 2)] {
        let (mut game, roller) = game(TABLE.name, &[result]);
        let before = life(&game);
        roll(&mut game, roller);
        assert_eq!(life(&game) - before, gained, "a roll of {result}");
        assert_eq!(rolled(&mut game), [(20, result)]);
    }
}

/// CR 706.3a: a row's possible results can be "a range with a single endpoint in the form"
/// "N+". The row's instruction reads the result as its amount.
#[test]
fn an_open_ended_row_runs_from_its_start_and_reads_the_result() {
    for (result, gained) in [(3, 1), (4, 4), (6, 6)] {
        let (mut game, roller) = game(OPEN_ENDED.name, &[result]);
        let before = life(&game);
        roll(&mut game, roller);
        assert_eq!(life(&game) - before, gained, "a roll of {result}");
    }
}

/// A roll with no table: the instruction after it reads the result as an amount.
#[test]
fn the_result_is_an_amount() {
    let (mut game, roller) = game(AMOUNT.name, &[14]);
    let before = life(&game);
    roll(&mut game, roller);
    assert_eq!(life(&game) - before, 14);
}

/// CR 706.1a: "the die must have N equally likely outcomes, numbered from 1 to N." With no
/// result fixed, the game's randomness rolls every face of a d20 and no other number.
#[test]
fn an_unfixed_roll_comes_up_each_face() {
    let mut seen = [false; 21];
    let (mut game, roller) = game(AMOUNT.name, &[]);
    for _ in 0..200 {
        roll(&mut game, roller);
        for (sides, result) in rolled(&mut game) {
            assert_eq!(sides, 20);
            assert!((1..=20).contains(&result), "{result}");
            seen[usize::from(result)] = true;
        }
    }
    assert!(seen[1..].iter().all(|&s| s), "{seen:?}");
}

/// Answers the open decisions with their first answer until a player has priority again,
/// returning how many asked which of the three looked-at cards to take.
fn finish_looking(game: &mut Game) -> usize {
    let mut takes = 0;
    loop {
        let d = game.current();
        if d.kind == DecisionKind::Priority {
            return takes;
        }
        if d.len() == 3 {
            takes += 1;
        }
        game.choose(Choice(0));
    }
}

/// CR 706.3b: the roll and its table "are all part of one ability". A row whose instruction
/// asks a choice pauses the resolution and runs it again once answered: the roll is made
/// once, its result holds through the question, and the question is asked once.
#[test]
fn a_row_that_asks_is_asked_once_and_rolls_once() {
    let (mut game, roller) = game(SEARCHER.name, &[15]);
    let hand = hand_size(&game);
    roll(&mut game, roller);
    assert_eq!(finish_looking(&mut game), 1, "the take is asked once");
    assert_eq!(hand_size(&game), hand + 1);
    assert_eq!(rolled(&mut game), [(20, 15)]);
}

/// A save records each roll's result, and a replay of it rolls the same, whatever the game's
/// own randomness would draw, through a row that pauses at a question.
#[test]
fn a_recorded_roll_replays() {
    let (mut live, roller) = game(SEARCHER.name, &[]);
    live.x.events.set_chance(Some(Chance::default()));
    roll(&mut live, roller);
    let paused = live.x.events.chance.as_deref().unwrap().clone().take();
    finish_looking(&mut live);
    // Only the rolls: which cards each player saw is a matter of the row that ran.
    let record: Vec<Random> = (live.x.events.take_chance().unwrap().take())
        .into_iter()
        .filter(|r| matches!(r, Random::Roll { .. }))
        .collect();
    let [Random::Roll { result, .. }] = record[..] else {
        panic!("one roll recorded: {record:?}");
    };
    assert!(result >= 10, "the game's seed rolls the row that asks");
    assert!(
        paused.iter().any(|r| matches!(r, Random::Roll { .. })),
        "a roll is recorded as it is made, before the question it leads to"
    );
    // The other row, to show the record and not the randomness decides.
    let other = if result < 10 { 15 } else { 4 };
    let altered: Vec<Random> = record
        .iter()
        .map(|&r| match r {
            Random::Roll { player, sides, .. } => Random::Roll {
                player,
                sides,
                result: other,
            },
            r => r,
        })
        .collect();
    for (record, expected) in [(record, result), (altered, other)] {
        let (mut replay, roller) = game(SEARCHER.name, &[]);
        let mut chance = Chance::default();
        chance.replay(record);
        replay.x.events.set_chance(Some(chance));
        roll(&mut replay, roller);
        finish_looking(&mut replay);
        assert_eq!(rolled(&mut replay), [(20, expected)]);
        let mut chance = replay.x.events.take_chance().unwrap();
        // The record holds only the rolls, so the cards the game shows are its own.
        let mismatch = chance.take_mismatch();
        assert!(
            !mismatch.is_some_and(|m| matches!(m.happened, Random::Roll { .. })),
            "{mismatch:?}"
        );
        assert_eq!(
            chance.next_recorded(),
            None,
            "the record's roll was taken once"
        );
    }
}

/// CR 207.2d: flavor words "have no special rules meaning". The searcher with its flavor word
/// plays as the one without.
#[test]
fn a_flavor_word_changes_nothing() {
    for result in [4, 15] {
        let hands: Vec<u32> = [SEARCHER.name, PLAIN_SEARCHER.name]
            .into_iter()
            .map(|name| {
                let (mut game, roller) = game(name, &[result]);
                roll(&mut game, roller);
                finish_looking(&mut game);
                hand_size(&game)
            })
            .collect();
        assert_eq!(hands[0], hands[1], "a roll of {result}");
    }
}
