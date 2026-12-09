//! "Put a creature card from among them onto the battlefield", as the Undercity's last room
//! says of the top ten cards of a library: the choice is among the revealed cards that pass
//! the filter (`Objects::Matching`), never a card of that kind deeper in the library.

use vellum_card::effect::build::{
    choose, creature, matching, put_onto_battlefield, reveal, sequence, those, top_of_library,
};
use vellum_card::{Effect, Objects, Place, Prompt, Purpose, PutOnto};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::card::{Ability, CardDef, Face, ManaCost, Players, Types};
use crate::facade::ids::Slot;
use crate::facade::state::{CounterKind, Zone};
use crate::facade::{CardTable, Choice, Decklist, Profile};

/// The top three cards of your library.
static TOP_THREE: Objects = top_of_library(&Players::You, 3);

/// "Reveal the top three cards of your library. Put a creature card from among them onto the
/// battlefield with three +1/+1 counters on it."
static EFFECT: Effect = sequence(&[
    reveal(TOP_THREE),
    choose(
        Players::You,
        matching(&TOP_THREE, creature()),
        Prompt::new(Purpose::Look)
            .most(1)
            .places(Place::Battlefield, Place::None),
    ),
    put_onto_battlefield(&PutOnto {
        objects: those(),
        under: None,
        tapped: false,
        linked: false,
        attacking: None,
        counters: Some((CounterKind::PlusOne, 3)),
    }),
]);

/// A sorcery of {W} with [`EFFECT`].
static THRONE: CardDef = CardDef {
    name: "Test Throne",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: ManaCost::new(0, [1, 0, 0, 0, 0, 0]),
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&EFFECT)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// A 2/2 creature with no abilities.
static BEAR: CardDef = CardDef {
    name: "Test Bear",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// A 3/3 creature, a different card from the bear, so a pick never takes one for the other
/// (identical cards are one answer).
static WOLF: CardDef = CardDef {
    name: "Test Wolf",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(3),
        toughness: Some(3),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// A 4/4 creature, below the revealed cards.
static GIANT: CardDef = CardDef {
    name: "Test Giant",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(4),
        toughness: Some(4),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &THRONE, &BEAR, &WOLF, &GIANT]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (2, "Test Throne"),
    (2, "Test Bear"),
    (2, "Test Wolf"),
    (4, "Test Giant"),
];

/// A game in `me`'s precombat main phase with `top` on top of their library, the first named
/// on top, and the throne cast with their one land and passed by both players. Returns the
/// game and the slots of the cards named.
fn thrown(top: &[&str]) -> (Game, Vec<Slot>) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let spell = g.give(g.me, THRONE.name, Zone::Hand);
    g.give(g.me, LAND.name, Zone::Battlefield);
    let mut placed: Vec<Slot> = top.iter().rev().map(|name| g.on_top(g.me, name)).collect();
    placed.reverse();
    g.pick(cast(spell));
    g.pass_both();
    (g, placed)
}

/// The objects the open decision offers.
fn offered(g: &mut Game) -> Vec<Slot> {
    let d = g.current();
    (0..d.len() as u16)
        .filter_map(|i| d.candidates.object(Choice(i)))
        .collect()
}

/// The creature cards among the top three are offered, and neither the land among them nor
/// the creature card just below them is.
#[test]
fn only_a_revealed_card_that_passes_the_filter_can_be_chosen() {
    let (mut g, placed) = thrown(&[BEAR.name, LAND.name, WOLF.name, GIANT.name]);
    let [first, land, third, below] = placed[..] else {
        unreachable!()
    };
    let mut choices = offered(&mut g);
    choices.sort_unstable();
    let mut expected = vec![first, third];
    expected.sort_unstable();
    assert_eq!(choices, expected, "not {land} or {below}");
    g.pick_object(third);
    assert_eq!(g.s.object(third).zone(), Zone::Battlefield);
    assert_eq!(g.s.counters_of(third, CounterKind::PlusOne), 3);
    for slot in [first, land, below] {
        assert_eq!(g.s.object(slot).zone(), Zone::Library);
    }
}

/// With no creature card among the revealed cards, nothing is put onto the battlefield, though
/// a creature card is just below them.
#[test]
fn a_creature_card_below_the_revealed_cards_is_never_put_onto_the_battlefield() {
    let (g, placed) = thrown(&[LAND.name, LAND.name, LAND.name, GIANT.name]);
    let below = placed[3];
    assert_eq!(g.s.object(below).zone(), Zone::Library);
    assert!(
        g.s.battlefield()
            .iter()
            .all(|&slot| g.s.definition_name(&g.t, slot) != GIANT.name),
        "no creature entered"
    );
}
