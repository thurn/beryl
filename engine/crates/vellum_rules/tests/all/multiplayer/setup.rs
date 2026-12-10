//! Starting a Commander game: the starting life total, who skips their first draw, the free
//! first mulligan of a multiplayer game, and where each commander starts.

use crate::facade::card::{CardDef, Face, Purpose, Supertypes, Types};
use crate::facade::ids::{LargeCardIx, Seat};
use crate::facade::state::{Zone, ZoneKey};
use crate::facade::{
    CardTable, Choice, Decision, DecisionKind, Decklist, GameTable, Large, Profile, Replay,
    Scratch, State, Step, TurnStep, apply, next,
};
use crate::{LAND, SPELL_A};
use vellum_kernel::format::Format;

/// A legendary creature to lead each test deck.
static COMMANDER: CardDef = CardDef {
    name: "Test Commander",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        name: "Test Commander",
        supertypes: Supertypes::LEGENDARY,
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &SPELL_A, &COMMANDER]);

/// A 99-card library: half lands, half spells nothing can pay for.
const LIBRARY: &Decklist = &[(50, "Test Land"), (49, "Test Spell A")];
const LEADER: &Decklist = &[(1, "Test Commander")];

/// A Commander game of `seats` seats, dealt in Large.
fn commander_game(seats: usize, seed: u64) -> (GameTable, State<Large>) {
    let t = GameTable::with_commanders(
        Format::COMMANDER,
        &CARDS,
        &vec![LIBRARY; seats],
        &vec![LEADER; seats],
        &[],
    )
    .unwrap();
    let s = State::<Large>::deal(&t, seed, Profile::EXACT).unwrap();
    (t, s)
}

fn decide(t: &GameTable, s: &mut State<Large>) -> Decision<Large> {
    match next(s, t, &mut Scratch::new(), &mut Replay) {
        Step::Decide(d) => d,
        Step::Over(o) => panic!("the game ended: {o:?}"),
    }
}

/// Plays first, answers each mulligan declaration with `mulligan(place, mulligans so far)`,
/// `place` being the player's place in turn order from the starting player (0 for the
/// starting player), puts the first card offered on the bottom, and passes, until the
/// starting player has priority in their first precombat main phase. Returns each mulligan
/// question asked, by the asked player's place.
fn to_first_main(
    t: &GameTable,
    s: &mut State<Large>,
    mulligan: impl Fn(usize, u8) -> bool,
) -> Vec<(Purpose, usize)> {
    let mut log = Vec::new();
    loop {
        let d = decide(t, s);
        let c = match d.prompt.purpose {
            Purpose::PlayOrDraw => Choice(0),
            Purpose::PutOnBottom => {
                log.push((d.prompt.purpose, place(s, d.player)));
                Choice(0)
            }
            Purpose::Mulligan => {
                let place = place(s, d.player);
                log.push((d.prompt.purpose, place));
                Choice(u16::from(mulligan(place, s.player(d.player).mulligans())))
            }
            _ if d.kind == DecisionKind::Priority && s.turn().step() == TurnStep::PrecombatMain => {
                return log;
            }
            _ => Choice(0),
        };
        apply(s, t, &mut Scratch::new(), &mut Replay, c);
    }
}

/// `player`'s place in turn order from the starting player.
fn place(s: &State<Large>, player: Seat) -> usize {
    turn_order(s).iter().position(|&p| p == player).unwrap()
}

/// The players in turn order from the starting player.
fn turn_order(s: &State<Large>) -> Vec<Seat> {
    s.players_in_turn_order_from(s.turn().starting_player(), s.players())
        .collect()
}

fn hand(s: &State<Large>, player: Seat) -> usize {
    s.zone(ZoneKey::Of(player, Zone::Hand)).count() as usize
}

/// Each seat's commander is in the command zone, and in no library or hand (CR 903.6).
fn assert_commanders_in_command_zone(t: &GameTable, s: &State<Large>) {
    let commander = t.index_named::<LargeCardIx>("Test Commander").unwrap();
    for seat in s.seated().in_seat_order() {
        assert_eq!(
            t.commander::<LargeCardIx>(seat).collect::<Vec<_>>(),
            [commander]
        );
        assert_eq!(t.deck_len(seat), 99);
        assert_eq!(s.library(seat).len() + hand(s, seat), 99);
        let zone = s.command_zone() & s.commanders_of(seat);
        assert_eq!(zone.count(), 1);
    }
}

#[test]
fn a_four_seat_commander_game_starts_at_40_with_a_free_first_mulligan() {
    let (t, mut s) = commander_game(4, 5);
    assert_eq!(t.seats(), 4);
    for seat in s.seated().in_seat_order() {
        assert_eq!(s.player(seat).life(), 40);
    }
    assert_commanders_in_command_zone(&t, &s);
    // The starting player mulligans once, the next player in turn order twice, and the
    // others keep their first seven.
    let log = to_first_main(&t, &mut s, |place, taken| match place {
        0 => taken < 1,
        1 => taken < 2,
        _ => false,
    });
    // The free first mulligan puts nothing on the bottom; the second puts one card there.
    let bottoms: Vec<usize> = log
        .iter()
        .filter(|&&(purpose, _)| purpose == Purpose::PutOnBottom)
        .map(|&(_, place)| place)
        .collect();
    assert_eq!(bottoms, [1]);
    let order = turn_order(&s);
    assert_eq!(s.player(order[0]).mulligans(), 1);
    assert_eq!(s.player(order[1]).mulligans(), 2);
    // Nobody skips their first draw (CR 103.8c): the starting player drew an eighth card.
    assert_eq!(s.turn().active(), order[0]);
    assert_eq!(hand(&s, order[0]), 8);
    assert_eq!(hand(&s, order[1]), 6);
    assert_eq!(hand(&s, order[2]), 7);
    assert_eq!(hand(&s, order[3]), 7);
    assert_commanders_in_command_zone(&t, &s);
}

#[test]
fn a_multiplayer_player_may_mulligan_once_more_than_their_hand_size() {
    let (t, mut s) = commander_game(3, 9);
    // The starting player mulligans as long as they are asked.
    let log = to_first_main(&t, &mut s, |place, _| place == 0);
    let asked = log
        .iter()
        .filter(|&&(purpose, place)| purpose == Purpose::Mulligan && place == 0)
        .count();
    // Eight mulligans, the first free, before the hand would be empty, and none after.
    assert_eq!(asked, 8);
    let starting = turn_order(&s)[0];
    assert_eq!(s.player(starting).mulligans(), 8);
    // Seven cards on the bottom, and the first draw.
    assert_eq!(hand(&s, starting), 1);
}

#[test]
fn a_two_seat_commander_game_skips_the_first_draw_and_has_no_free_mulligan() {
    let (t, mut s) = commander_game(2, 5);
    for seat in s.seated().in_seat_order() {
        assert_eq!(s.player(seat).life(), 40);
    }
    let log = to_first_main(&t, &mut s, |place, taken| place == 0 && taken < 1);
    assert!(log.contains(&(Purpose::PutOnBottom, 0)));
    let order = turn_order(&s);
    // The mulligan cost a card, and the starting player skipped their first draw (CR 103.8a).
    assert_eq!(hand(&s, order[0]), 6);
    assert_eq!(hand(&s, order[1]), 7);
    assert_commanders_in_command_zone(&t, &s);
}

#[test]
fn six_seats_are_dealt_in_turn_order_and_each_draws_on_their_first_turn() {
    let (t, mut s) = commander_game(6, 2);
    assert_eq!(t.seats(), 6);
    assert_commanders_in_command_zone(&t, &s);
    let log = to_first_main(&t, &mut s, |place, taken| place == 5 && taken < 1);
    // Every seat declares, in turn order from the starting player, and the last seat's
    // free mulligan asks it again.
    let declared: Vec<usize> = log.iter().map(|&(_, place)| place).collect();
    assert_eq!(declared, [0, 1, 2, 3, 4, 5, 5]);
    let order = turn_order(&s);
    assert_eq!(hand(&s, order[0]), 8);
    for &seat in &order[1..] {
        assert_eq!(hand(&s, seat), 7);
        assert_eq!(s.player(seat).life(), 40);
    }
    assert_commanders_in_command_zone(&t, &s);
}
