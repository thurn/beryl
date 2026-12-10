//! Commander damage: a player dealt 21 or more combat damage by one commander over the game
//! loses (CR 903.10a, checked as the state-based action of CR 704.6c). Each game is a
//! Commander game of four seats, P0 to P3, unless the test says otherwise.

use crate::facade::card::{CardDef, Face, ManaCost, Supertypes, Types};
use crate::facade::combat::damage;
use crate::facade::game::Game;
use crate::facade::ids::Seat;
use crate::facade::replacement::event::{Event, LossCause, Recipient, Sink};
use crate::facade::state::Zone;
use crate::facade::{
    CardTable, Choice, DecisionKind, Decklist, GameTable, Large, Observation, Profile, Replay,
    Scratch, State, Step, apply, concede, next,
};
use crate::{LAND, SPELL_A};
use vellum_kernel::format::Format;

type Slot = <Large as crate::facade::Layout>::Slot;

/// A legendary 7/7 creature, so three combats deal 21.
static COMMANDER: CardDef = vellum_card::card(
    "Test Damage Commander",
    &[Face {
        supertypes: Supertypes::LEGENDARY,
        types: Types::CREATURE,
        cost: ManaCost::new(1, [1, 0, 0, 0, 0, 0]),
        power: Some(7),
        toughness: Some(7),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &SPELL_A, &COMMANDER]);

const LIBRARY: &Decklist = &[(50, "Test Land"), (49, "Test Spell A")];
const LEADER: &Decklist = &[(1, "Test Damage Commander")];

struct Pod {
    t: GameTable,
    s: State<Large>,
    x: Scratch<Large>,
}

/// A Commander game of `seats` seats, every player having kept their opening hand, with each
/// commander on the battlefield.
fn pod(seats: usize) -> Pod {
    let t = GameTable::with_commanders(
        Format::COMMANDER,
        &CARDS,
        &vec![LIBRARY; seats],
        &vec![LEADER; seats],
        &[],
    )
    .unwrap();
    let mut s = State::<Large>::deal(&t, 7, Profile::EXACT).unwrap();
    let mut x = Scratch::recording();
    loop {
        match next(&mut s, &t, &mut x, &mut Replay) {
            Step::Decide(d) if d.kind == DecisionKind::Priority => break,
            Step::Decide(_) => apply(&mut s, &t, &mut x, &mut Replay, Choice(0)),
            Step::Over(o) => panic!("the game ended: {o:?}"),
        }
    }
    let mut g = Pod { t, s, x };
    for seat in g.s.seated().in_seat_order() {
        let slot = g.commander(seat);
        g.s.board().place(slot, Zone::Battlefield).unwrap();
    }
    crate::facade::rederive(&mut g.s, &g.t).unwrap();
    g.x.events.drain();
    g
}

impl Pod {
    /// `player`'s commander.
    fn commander(&self, player: Seat) -> Slot {
        let commanders: Vec<_> = crate::fixture_slots(self.s.commanders_of(player)).collect();
        assert_eq!(commanders.len(), 1);
        commanders[0]
    }

    /// `source` deals `victim` `amount` damage, combat damage when `combat`.
    fn deal(&mut self, source: Slot, victim: Seat, amount: u64, combat: bool) {
        let source = self.s.object_ref(source);
        let mut game = Game::new(&mut self.s, &self.t, &mut self.x.events);
        let dealt = damage::deal(&mut game, source, Recipient::Player(victim), amount, combat);
        assert_eq!(dealt.unwrap(), amount);
    }

    /// Performs state-based actions up to the next decision, and returns the players who left
    /// the game meanwhile, with why.
    fn check(&mut self) -> Vec<(Seat, LossCause<Large>)> {
        match next(&mut self.s, &self.t, &mut self.x, &mut Replay) {
            Step::Decide(_) => {}
            Step::Over(o) => panic!("the game ended: {o:?}"),
        }
        self.x
            .events
            .drain()
            .filter_map(|e| match e {
                Event::LeftGame { player, cause } => Some((player, cause)),
                _ => None,
            })
            .collect()
    }

    fn life(&self, player: Seat) -> i64 {
        self.s.player(player).life()
    }
}

/// CR 903.10a: P0's commander deals P1 7 combat damage in each of three combats. The 21st
/// point loses P1 the game, though they have life left, and the game goes on without them. Six
/// seats go through the same path.
#[test]
fn twenty_one_combat_damage_from_one_commander_loses() {
    for seats in [4, 6] {
        let mut g = pod(seats);
        let commander = g.commander(Seat::P0);
        for combat in 1..=3u8 {
            g.deal(commander, Seat::P1, 7, true);
            assert_eq!(g.s.commander_damage(Seat::P1, commander), 7 * combat);
            let left = g.check();
            if combat < 3 {
                assert!(left.is_empty(), "{seats} seats, combat {combat}: {left:?}");
            } else {
                assert_eq!(
                    left,
                    [(Seat::P1, LossCause::CommanderDamage)],
                    "{seats} seats"
                );
            }
        }
        assert!(g.life(Seat::P1) > 0, "the loss is not to life");
        assert!(!g.s.players().contains(Seat::P1));
        assert_eq!(g.s.players().count() as usize, seats - 1);
        assert_eq!(g.s.outcome(), None);
        // Every player sees it.
        for viewer in g.s.players().in_seat_order() {
            let o = Observation::new(&g.s, viewer);
            assert_eq!(o.commander_damage(Seat::P1, commander), 21);
        }
    }
}

/// Commander damage counts by commander, not in total: 20 from P0's commander and 10 from P2's
/// is 30 combat damage from commanders, and no 21 from either.
#[test]
fn twenty_from_one_commander_and_ten_from_another_does_not_lose() {
    let mut g = pod(4);
    let (mine, theirs) = (g.commander(Seat::P0), g.commander(Seat::P2));
    let before = g.life(Seat::P1);
    for amount in [7, 7, 6] {
        g.deal(mine, Seat::P1, amount, true);
    }
    g.deal(theirs, Seat::P1, 10, true);
    assert_eq!(g.check(), []);
    assert_eq!(g.s.commander_damage(Seat::P1, mine), 20);
    assert_eq!(g.s.commander_damage(Seat::P1, theirs), 10);
    assert_eq!(g.s.commander_damage(Seat::P3, mine), 0);
    assert!(g.s.players().contains(Seat::P1));
    assert_eq!(g.life(Seat::P1), before - 30);
}

/// Only combat damage counts (CR 903.10a): 21 noncombat damage from a commander loses the
/// player 21 life and records nothing.
#[test]
fn noncombat_damage_from_a_commander_does_not_count() {
    let mut g = pod(4);
    let commander = g.commander(Seat::P0);
    let before = g.life(Seat::P1);
    g.deal(commander, Seat::P1, 21, false);
    assert_eq!(g.check(), []);
    assert_eq!(g.life(Seat::P1), before - 21);
    assert_eq!(g.s.commander_damage(Seat::P1, commander), 0);
}

/// A copy of a commander is another object, not the card designated as the commander
/// (CR 903.3), so its combat damage is no commander's.
#[test]
fn combat_damage_from_a_copy_of_a_commander_does_not_count() {
    let mut g = pod(4);
    let commander = g.commander(Seat::P0);
    let copy =
        (g.s.make_card_copy(&g.t, &mut Sink::off(), commander, Seat::P0)).unwrap();
    crate::facade::rederive(&mut g.s, &g.t).unwrap();
    for _ in 0..3 {
        g.deal(copy, Seat::P1, 7, true);
    }
    assert_eq!(g.check(), []);
    assert_eq!(g.s.commander_damage(Seat::P1, commander), 0);
    assert_eq!(g.s.commander_damage(Seat::P1, copy), 0);
    assert!(g.s.players().contains(Seat::P1));
}

/// A player who has left the game keeps the commander damage they were dealt, but the
/// state-based action no longer looks at them (CR 800.4a): they can't lose a second time.
#[test]
fn a_player_who_has_left_keeps_their_damage_and_is_not_checked() {
    let mut g = pod(4);
    let commander = g.commander(Seat::P0);
    g.deal(commander, Seat::P1, 14, true);
    concede(&mut g.s, &g.t, &mut g.x, Seat::P1);
    g.x.events.drain();
    assert!(!g.s.players().contains(Seat::P1));
    assert_eq!(g.s.commander_damage(Seat::P1, commander), 14);
    g.s.add_commander_damage(Seat::P1, commander, 7);
    assert_eq!(g.s.commander_damage(Seat::P1, commander), 21);
    assert_eq!(g.check(), []);
    assert_eq!(g.s.players().count(), 3);
    assert_eq!(g.s.outcome(), None);
}
