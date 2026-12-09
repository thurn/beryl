//! Paying mana costs from stacks of identical mana tokens in `State<Large>`, where one slot
//! stands for many tokens and a payment counts each of them as a source.

use vellum_card::prelude::{
    Ability, Amount, CardDef, CounterKind, Face, ManaColor, ManaCost, ManaSet, Replacement, Types,
    card,
};
use vellum_kernel::query::Copiable;
use vellum_kernel::zone::Place;

use super::LAND;
use super::cast::{Game, TREASURE};
use crate::facade::card::{Castings, FaceIx};
use crate::facade::ids::{LargeCardIx, LargeSlot, Seat, SlotId as _};
use crate::facade::state::Zone;
use crate::facade::{
    CardTable, Choice, Decision, DecisionKind, Decklist, GameTable, Large, Opt, Profile, Replay,
    Scratch, State, Step, apply, next,
};

static X_AMOUNT: Amount = Amount::X;

/// "{X}: This artifact enters with X charge counters on it.", so that the counters say how much
/// mana a payment found.
static X_ARTIFACT: CardDef = card(
    "Test Stack X Artifact",
    &[Face::EMPTY
        .cost(ManaCost::X)
        .types(Types::ARTIFACT)
        .abilities(&[Ability::replacing(&Replacement::enters_with_counters(
            CounterKind::Charge,
            &X_AMOUNT,
        ))])],
);

/// "{T}: Add {C}." on an artifact: a token whose mana a payment taps for and keeps.
static ROCK: CardDef = card(
    "Test Stack Rock",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ARTIFACT)
        .abilities(&[Ability::tap_for_mana(ManaSet::one(ManaColor::Colorless))])],
);

static TABLE: CardTable = CardTable::new(&[&LAND, &X_ARTIFACT, &ROCK, &TREASURE]);

// The tokens are in the deck only so that the game table indexes them.
static DECK: &Decklist = &[
    (2, X_ARTIFACT.name),
    (1, ROCK.name),
    (1, TREASURE.name),
    (36, "Test Land"),
];

/// Puts a stack of `count` tokens of `def` onto the battlefield under `owner`'s control.
fn token_stack(t: &GameTable, s: &mut State<Large>, owner: Seat, def: &CardDef, count: u64) {
    let card = t.index_of::<LargeCardIx>(def).unwrap();
    let slot = LargeSlot::pool()
        .find(|&slot| s.object(slot).zone() == Zone::Nowhere)
        .expect("a free pool slot");
    s.make_token_stack(t, slot, owner, Copiable::of_card(card), count)
        .unwrap();
    s.move_object(
        &mut vellum_kernel::event::Sink::off(),
        slot,
        Zone::Battlefield,
        Place::Top,
    )
    .unwrap();
}

fn find(d: &Decision<Large>, opt: Opt<Large>) -> Choice {
    let i = (0..d.candidates.len())
        .find(|&i| d.candidates.option(Choice(i as u16)) == Some(opt))
        .expect("expected option in decision");
    Choice(i as u16)
}

/// Casts the X artifact with token stacks of `stacks` sizes of `def` and nothing else to pay
/// with, choosing the largest X offered, and returns that X and the counters it entered with.
fn largest_x(def: &CardDef, stacks: &[u64]) -> (u64, u64) {
    let mut g = Game::with(&TABLE, DECK, Profile::EXACT);
    let me = g.me;
    let spell = g.give(me, X_ARTIFACT.name, Zone::Hand);
    let mut large = g.s.widen();
    let spell: LargeSlot = spell.to().unwrap();
    for &count in stacks {
        token_stack(&g.t, &mut large, me, def, count);
    }
    let mut x = Scratch::<Large>::new();
    let Step::Decide(d) = next(&mut large, &g.t, &mut x, &mut Replay) else {
        panic!("expected priority");
    };
    let cast = Opt::Cast {
        slot: spell,
        face: FaceIx::FRONT,
        costs: Castings::NONE,
    };
    apply(&mut large, &g.t, &mut x, &mut Replay, find(&d, cast));
    let Step::Decide(d) = next(&mut large, &g.t, &mut x, &mut Replay) else {
        panic!("expected the X decision");
    };
    assert_eq!(d.kind, DecisionKind::X);
    let most = (0..d.candidates.len())
        .filter_map(|i| match d.candidates.option(Choice(i as u16)) {
            Some(Opt::Number(n)) => Some(n),
            _ => None,
        })
        .max()
        .expect("a number option");
    apply(
        &mut large,
        &g.t,
        &mut x,
        &mut Replay,
        find(&d, Opt::Number(most)),
    );
    loop {
        match next(&mut large, &g.t, &mut x, &mut Replay) {
            Step::Decide(d) => {
                if d.kind == DecisionKind::Priority && d.player == me && large.stack().is_empty() {
                    break;
                }
                apply(&mut large, &g.t, &mut x, &mut Replay, Choice(0));
            }
            Step::Over(o) => panic!("unexpected game over: {o:?}"),
        }
    }
    (most, large.counters_of(spell, CounterKind::Charge))
}

#[test]
fn one_stack_of_300_rocks_pays_x_of_300() {
    assert_eq!(largest_x(&ROCK, &[300]), (300, 300));
}

#[test]
fn one_stack_of_300_treasures_pays_x_of_300() {
    assert_eq!(largest_x(&TREASURE, &[300]), (300, 300));
}

#[test]
fn two_stacks_of_200_rocks_pay_x_of_400() {
    assert_eq!(largest_x(&ROCK, &[200, 200]), (400, 400));
}

#[test]
fn two_stacks_of_200_treasures_pay_x_of_400() {
    assert_eq!(largest_x(&TREASURE, &[200, 200]), (400, 400));
}
