//! Looking at the top card of a library any time, playing lands and casting spells from it,
//! coven and party, with test-only cards: "You may look at the top card of your library any
//! time." ([`PlayerRules::LOOK_AT_TOP_OF_LIBRARY`]), "You may play lands from the top of your
//! library." (`Governed::PlayLandsFrom(Zone::Library)`), "Coven — As long as you control three
//! or more creatures with different powers, you may cast creature spells from the top of your
//! library." (`Governed::CastFromLibraryTop`, `Amount::DifferentPowers`) and "the number of
//! creatures in your party" (`Amount::Party`).

use vellum_card::prelude::{
    Ability, Amount, CardDef, Comparison, Condition, Effect, Face, Filter, Governed, ManaCost,
    Objects, PlayerRules, Players, RuleChange, Subtype, Subtypes, Types, When, Zone as CardZone,
    card,
};

use super::LAND;
use super::cast::{BEAR, Game, PONDER, cast};
use crate::facade::ids::{Seat, Slot};
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, Decklist, Opt, Profile};

const CREATURES_YOU_CONTROL: Objects = Objects::All {
    zone: CardZone::Battlefield,
    filter: Filter::All(&[Filter::Types(Types::CREATURE), Filter::Whose(&Players::You)]),
};

/// Augur of Autumn's three abilities, on a 2/3.
static AUGUR: CardDef = card(
    "Test Augur",
    &[Face::EMPTY
        .types(Types::CREATURE)
        .power_toughness(2, 3)
        .abilities(&[
            Ability::rule_change(&RuleChange {
                players: Players::You,
                what: Governed::Player(PlayerRules::LOOK_AT_TOP_OF_LIBRARY),
                when: When::AsUsual,
            }),
            Ability::rule_change(&RuleChange {
                players: Players::You,
                what: Governed::PlayLandsFrom(CardZone::Library),
                when: When::AsUsual,
            }),
            Ability::rule_change(&RuleChange {
                players: Players::You,
                what: Governed::CastFromLibraryTop(Filter::Types(Types::CREATURE)),
                when: When::AsUsual,
            })
            .only_if(&Condition::Compare(
                Amount::DifferentPowers(&CREATURES_YOU_CONTROL),
                Comparison::AtLeast,
                Amount::Fixed(3),
            ))
            .coven(),
        ])],
);

static ONE: CardDef = card(
    "Test One",
    &[Face::EMPTY
        .types(Types::CREATURE)
        .subtypes(Subtypes::of(&[]))
        .power_toughness(1, 1)],
);
static THREE: CardDef = card(
    "Test Three",
    &[Face::EMPTY
        .types(Types::CREATURE)
        .subtypes(Subtypes::of(&[]))
        .power_toughness(3, 1)],
);
static CLERIC_WIZARD: CardDef = card(
    "Test Cleric Wizard",
    &[Face::EMPTY
        .types(Types::CREATURE)
        .subtypes(Subtypes::of(&[Subtype::Cleric, Subtype::Wizard]))
        .power_toughness(1, 1)],
);
static ROGUE: CardDef = card(
    "Test Rogue",
    &[Face::EMPTY
        .types(Types::CREATURE)
        .subtypes(Subtypes::of(&[Subtype::Rogue]))
        .power_toughness(1, 1)],
);
static WARRIOR: CardDef = card(
    "Test Warrior",
    &[Face::EMPTY
        .types(Types::CREATURE)
        .subtypes(Subtypes::of(&[Subtype::Warrior]))
        .power_toughness(1, 1)],
);
static ALL_FOUR: CardDef = card(
    "Test Party Of One",
    &[Face::EMPTY
        .types(Types::CREATURE)
        .subtypes(Subtypes::of(&[
            Subtype::Cleric,
            Subtype::Rogue,
            Subtype::Warrior,
            Subtype::Wizard,
        ]))
        .power_toughness(1, 1)],
);

/// A free sorcery: "You gain life equal to the number of creatures in your party."
static PARTY: CardDef = card(
    "Test Party Count",
    &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&Effect::GainLife {
            player: Players::You,
            amount: Amount::Party(Players::You),
        })])],
);

/// A free sorcery: "You gain life equal to the number of different powers among creatures you
/// control."
static POWERS: CardDef = card(
    "Test Power Count",
    &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&Effect::GainLife {
            player: Players::You,
            amount: Amount::DifferentPowers(&CREATURES_YOU_CONTROL),
        })])],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &BEAR,
    &PONDER,
    &AUGUR,
    &ONE,
    &THREE,
    &CLERIC_WIZARD,
    &ROGUE,
    &WARRIOR,
    &ALL_FOUR,
    &PARTY,
    &POWERS,
]);

const DECK: &Decklist = &[
    (20, "Test Land"),
    (4, "Test Bear"),
    (4, "Test Ponder"),
    (2, "Test Augur"),
    (2, "Test One"),
    (2, "Test Three"),
    (2, "Test Cleric Wizard"),
    (2, "Test Rogue"),
    (2, "Test Warrior"),
    (2, "Test Party Of One"),
    (2, "Test Party Count"),
    (2, "Test Power Count"),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// The top card of `player`'s library.
fn top(g: &Game, player: Seat) -> Slot {
    *g.s.library(player).last().expect("a library card")
}

/// Whether the open priority decision offers playing the land in `slot`.
fn offers_land(g: &mut Game, slot: Slot) -> bool {
    let d = g.current();
    (0..d.len()).any(|i| d.candidates.option(Choice(i as u16)) == Some(Opt::PlayLand(slot)))
}

/// Gives `player` three lands and the creatures of `powers`, with Test Augur.
fn coven(g: &mut Game, player: Seat, creatures: &[&str]) {
    g.give(player, "Test Augur", Zone::Battlefield);
    for name in creatures {
        g.give(player, name, Zone::Battlefield);
    }
    for _ in 0..3 {
        g.give(player, "Test Land", Zone::Battlefield);
    }
}

#[test]
fn the_controller_learns_the_top_card_and_the_opponent_does_not() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let mine = g.on_top(me, "Test Bear");
    let theirs = top(&g, them);
    g.decide();
    assert!(!g.s.knows(me, mine), "no rule lets a player look yet");
    let known = |g: &Game| (g.s.knows(me, theirs), g.s.knows(them, theirs));
    let before = known(&g);

    g.give(me, "Test Augur", Zone::Battlefield);
    g.decide();
    assert!(g.s.knows(me, mine));
    assert!(!g.s.knows(them, mine), "the opponent never learns it");
    assert_eq!(
        known(&g),
        before,
        "the opponent's top card is not looked at"
    );
}

#[test]
fn a_land_on_top_is_a_land_play_until_the_land_play_is_used() {
    let mut g = game();
    let me = g.me;
    g.give(me, "Test Augur", Zone::Battlefield);
    let on_top = g.on_top(me, "Test Land");
    assert!(offers_land(&mut g, on_top));

    g.pick(Opt::PlayLand(on_top));
    assert_eq!(g.s.object(on_top).zone(), Zone::Battlefield);
    assert_eq!(g.s.player(me).lands_played(), 1);

    // The next top card is a land too, but the turn's land play is used.
    let next = g.on_top(me, "Test Land");
    assert!(!offers_land(&mut g, next));
    // The new top card is known after the land play, at the next decision.
    g.decide();
    assert!(g.s.knows(me, next));
}

#[test]
fn coven_lets_a_creature_on_top_be_cast_and_counts_different_powers() {
    let mut g = game();
    let me = g.me;
    // Three creatures of power 2: three creatures, but one power.
    coven(&mut g, me, &["Test Bear", "Test Bear"]);
    let bear = g.on_top(me, "Test Bear");
    assert!(!g.offers_cast(bear), "powers 2, 2 and 2 are one power");

    // Powers 1, 2 and 3.
    g.give(me, "Test One", Zone::Battlefield);
    g.give(me, "Test Three", Zone::Battlefield);
    assert!(g.offers_cast(bear));
}

#[test]
fn a_noncreature_spell_on_top_is_not_castable() {
    let mut g = game();
    let me = g.me;
    coven(&mut g, me, &["Test One", "Test Three"]);
    let ponder = g.on_top(me, "Test Ponder");
    assert!(!g.offers_cast(ponder));
    let bear = g.on_top(me, "Test Bear");
    assert!(g.offers_cast(bear));
}

#[test]
fn the_opponent_casts_and_plays_nothing_from_their_library() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    coven(&mut g, me, &["Test One", "Test Three"]);
    g.main(them);
    for _ in 0..3 {
        g.give(them, "Test Land", Zone::Battlefield);
    }
    let bear = g.on_top(them, "Test Bear");
    assert!(!g.offers_cast(bear));
    let land = g.on_top(them, "Test Land");
    assert!(!offers_land(&mut g, land));
}

#[test]
fn the_next_top_card_is_known_only_after_the_cast() {
    let mut g = game();
    let me = g.me;
    coven(&mut g, me, &["Test One", "Test Three"]);
    let next = g.on_top(me, "Test Ponder");
    let bear = g.on_top(me, "Test Bear");
    g.decide();
    assert!(g.s.knows(me, bear) && !g.s.knows(me, next));

    g.pick(cast(bear));
    assert_eq!(g.s.object(bear).zone(), Zone::Stack);
    // The cast is complete, so the new top card is known at the next decision.
    g.decide();
    assert!(g.s.knows(me, next));
    assert!(!g.s.knows(g.them, next));
}

/// Casts the free sorcery `name` and returns the life `player` gained from it.
fn gained(g: &mut Game, name: &str) -> i64 {
    let me = g.me;
    let spell = g.give(me, name, Zone::Hand);
    let before = i64::from(g.s.player(me).life());
    g.pick(cast(spell));
    g.pass_both();
    i64::from(g.s.player(me).life()) - before
}

#[test]
fn a_party_counts_each_creature_once_for_the_largest_result() {
    let mut g = game();
    let me = g.me;
    g.give(me, "Test Cleric Wizard", Zone::Battlefield);
    g.give(me, "Test Rogue", Zone::Battlefield);
    assert_eq!(gained(&mut g, "Test Party Count"), 2);

    let mut g = game();
    g.give(me, "Test Warrior", Zone::Battlefield);
    g.give(me, "Test Warrior", Zone::Battlefield);
    assert_eq!(gained(&mut g, "Test Party Count"), 1);

    let mut g = game();
    g.give(me, "Test Party Of One", Zone::Battlefield);
    g.give(me, "Test Rogue", Zone::Battlefield);
    assert_eq!(gained(&mut g, "Test Party Count"), 2);
}

#[test]
fn different_powers_count_each_power_once() {
    let mut g = game();
    let me = g.me;
    g.give(me, "Test One", Zone::Battlefield);
    g.give(me, "Test Rogue", Zone::Battlefield);
    g.give(me, "Test Bear", Zone::Battlefield);
    assert_eq!(gained(&mut g, "Test Power Count"), 2);
}
