//! Connive, learn and clash: the keyword actions that draw, discard, bring in a card from
//! outside the game, or reveal the top of a library.

use vellum_card::prelude::*;
use vellum_card::{KeywordEffect, SubtypeWords};
use vellum_kernel::format::Format;
use vellum_kernel::two_player::TwoPlayerSeat as _;

use super::cast::Game;
use super::{LAND, begin};
use crate::facade::ids::Seat;
use crate::facade::state::ZoneKey;
use crate::facade::zone::Place;
use crate::facade::{
    CardTable, Decision, DecisionKind, Decklist, GameTable, Opt, Profile, Scratch, Slot, State,
};

const fn creature() -> Face {
    Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        has_mana_cost: true,
        ..Face::EMPTY
    }
}

const fn sorcery(abilities: &'static [Ability]) -> Face {
    Face {
        types: Types::SORCERY,
        abilities,
        has_mana_cost: true,
        ..Face::EMPTY
    }
}

static CONNIVE_ONE: Effect = connives(this());
static CONNIVE_TWO: Effect = connives_n(this(), 2);

/// A 1/1 with "When this creature enters, it connives."
static CONNIVER: CardDef = card(
    "Test Conniver",
    &[Face {
        abilities: &[when_enters(&CONNIVE_ONE)],
        ..creature()
    }],
);

/// A 1/1 with "When this creature enters, it connives 2."
static CONNIVER_TWO: CardDef = card(
    "Test Conniver Two",
    &[Face {
        abilities: &[when_enters(&CONNIVE_TWO)],
        ..creature()
    }],
);

/// A vanilla 1/1, the nonland card to discard.
static BEAR: CardDef = card("Test Bear", &[creature()]);

/// A 1/1 with mana value 1, for a clash.
static ONE_DROP: CardDef = card(
    "Test One Drop",
    &[creature().cost(ManaCost::new(1, [0; 6]))],
);

/// "Each creature connives."
static EVERY_CREATURE_CONNIVES: CardDef = card(
    "Test Mass Connive",
    &[sorcery(&[Ability::spell().effect(&Effect::Keyword(
        &KeywordEffect::Connive {
            objects: Objects::All {
                zone: Zone::Battlefield,
                filter: Filter::Types(Types::CREATURE),
            },
            count: Amount::Fixed(1),
        },
    ))])],
);

static LEARN: Effect = learn();

/// "Learn."
static LEARNING: CardDef = card(
    "Test Learning",
    &[sorcery(&[Ability::spell().effect(&LEARN)])],
);

/// A Lesson sorcery that does nothing, for the sideboard.
static LESSON: CardDef = card(
    "Test Lesson",
    &[Face {
        subtypes: SubtypeWords::new(Subtypes::of(&[Subtype::Lesson])),
        ..sorcery(&[Ability::spell().effect(&Effect::NOTHING)])
    }],
);

static DRAW_ONE: Effect = draw(you(), 1);
static CLASH_THEN_DRAW: [Effect; 2] = [
    clash_with_an_opponent(),
    if_then(Condition::WonClash, &DRAW_ONE),
];

/// "Clash with an opponent. If you win, draw a card."
static CLASH: CardDef = card(
    "Test Clash",
    &[sorcery(&[
        Ability::spell().effect(&Effect::Sequence(&CLASH_THEN_DRAW))
    ])],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &CONNIVER,
    &CONNIVER_TWO,
    &BEAR,
    &ONE_DROP,
    &EVERY_CREATURE_CONNIVES,
    &LEARNING,
    &LESSON,
    &CLASH,
]);
const DECK: &Decklist = &[
    (20, "Test Land"),
    (2, "Test Conniver"),
    (1, "Test Conniver Two"),
    (4, "Test Bear"),
    (2, "Test One Drop"),
    (1, "Test Mass Connive"),
    (1, "Test Learning"),
    (1, "Test Clash"),
];
const SIDEBOARD: &Decklist = &[(1, "Test Lesson")];
const NO_SIDEBOARD: &Decklist = &[];

/// A game of [`DECK`] mirrors with empty hands, each player with `sideboard`, in the starting
/// player's main phase.
fn game(sideboard: &Decklist) -> Game {
    let t = GameTable::with_sideboards(
        Format::CONSTRUCTED,
        &CARDS,
        [DECK, DECK],
        [sideboard, sideboard],
    )
    .unwrap();
    let mut s = State::new(&t, 5, Profile::EXACT).unwrap();
    begin(&t, &mut s);
    let me = s.turn().starting_player();
    for p in Seat::BOTH {
        for slot in crate::fixture_slots(s.zone(ZoneKey::Of(p, Zone::Hand))) {
            s.move_object(
                &mut crate::facade::replacement::event::Sink::off(),
                slot,
                Zone::Library,
                Place::Bottom,
            )
            .unwrap();
        }
    }
    let mut g = Game {
        t,
        s,
        x: Scratch::new(),
        me,
        them: me.opponent(),
    };
    g.main(me);
    g
}

/// Casts the card named `name` from `me`'s hand, returning its slot.
fn cast(g: &mut Game, name: &str) -> Slot {
    let slot = g.give(g.me, name, Zone::Hand);
    g.pick(Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs: Castings::NONE,
    });
    slot
}

fn plus_ones(g: &Game, slot: Slot) -> u32 {
    g.s.counters_of(slot, CounterKind::PlusOne).into()
}

fn count(g: &Game, player: Seat, zone: Zone) -> u32 {
    g.s.zone(ZoneKey::Of(player, zone)).count()
}

/// The first card of `player`'s hand.
fn first_in_hand(g: &Game, player: Seat) -> Slot {
    crate::fixture_slots(g.s.zone(ZoneKey::Of(player, Zone::Hand)))
        .next()
        .expect("a card in hand")
}

/// Answers the open decision with the object named `name` it offers. A resolution's draws are
/// not in the state until it ends, so a card it drew is found among the decision's candidates.
fn pick_named(g: &mut Game, name: &str) {
    let d = g.decide();
    let slot = (0..d.len())
        .filter_map(|i| d.candidates.object(crate::facade::Choice(i as u16)))
        .find(|&slot| g.s.definition_name(&g.t, slot) == name)
        .unwrap_or_else(|| panic!("{name} not offered in {d:?}"));
    g.pick_object(slot);
}

/// The numbers a mode decision offers, in order.
fn numbers(d: &Decision) -> Vec<u8> {
    (0..d.len())
        .filter_map(
            |i| match d.candidates.option(crate::facade::Choice(i as u16)) {
                Some(Opt::Number(n)) => Some(n),
                _ => None,
            },
        )
        .collect()
}

#[test]
fn a_conniver_that_left_still_draws_and_discards_and_gets_no_counter() {
    let mut g = game(NO_SIDEBOARD);
    g.give(g.me, BEAR.name, Zone::Hand);
    g.on_top(g.me, LAND.name);
    let conniver = cast(&mut g, CONNIVER.name);
    g.pass_both();
    // Its enters trigger waits on the stack; the creature leaves before it resolves.
    g.s.move_object(
        &mut crate::facade::replacement::event::Sink::off(),
        conniver,
        Zone::Graveyard,
        Place::Top,
    )
    .unwrap();
    g.pass_both();
    let discard = g.decide();
    assert_eq!(discard.prompt.purpose, Purpose::Discard, "{discard:?}");
    assert_eq!(
        discard.len(),
        2,
        "the card drawn and the one held: {discard:?}"
    );
    pick_named(&mut g, BEAR.name);
    assert_eq!(count(&g, g.me, Zone::Hand), 1);
    assert_eq!(
        g.s.definition_name(&g.t, first_in_hand(&g, g.me)),
        LAND.name
    );
    assert!(
        g.s.battlefield()
            .iter()
            .all(|&slot| plus_ones(&g, slot) == 0),
        "no counter on anything"
    );
}

#[test]
fn connive_two_discarding_a_land_and_a_nonland_card_puts_one_counter() {
    let mut g = game(NO_SIDEBOARD);
    g.on_top(g.me, LAND.name);
    g.on_top(g.me, BEAR.name);
    let conniver = cast(&mut g, CONNIVER_TWO.name);
    g.pass_both();
    g.pass_both();
    let d = g.decide();
    assert_eq!(d.prompt.purpose, Purpose::Discard, "{d:?}");
    assert_eq!(d.len(), 2, "the two cards drawn: {d:?}");
    // The second discard is the last card, so it asks nothing.
    pick_named(&mut g, LAND.name);
    assert_eq!(g.current().kind, DecisionKind::Priority);
    assert_eq!(count(&g, g.me, Zone::Hand), 0);
    assert_eq!(count(&g, g.me, Zone::Graveyard), 2);
    assert_eq!(plus_ones(&g, conniver), 1);
}

#[test]
fn two_permanents_connive_one_at_a_time_in_turn_order() {
    let mut g = game(NO_SIDEBOARD);
    let mine = g.give(g.me, BEAR.name, Zone::Battlefield);
    let theirs = g.give(g.them, BEAR.name, Zone::Battlefield);
    g.on_top(g.me, BEAR.name);
    g.on_top(g.them, BEAR.name);
    g.give(g.me, LAND.name, Zone::Hand);
    g.give(g.them, LAND.name, Zone::Hand);
    cast(&mut g, EVERY_CREATURE_CONNIVES.name);
    g.pass_both();
    // The active player's creature connives first, then the other player's.
    let first = g.decide();
    assert_eq!(
        (first.prompt.purpose, first.player),
        (Purpose::Discard, g.me)
    );
    pick_named(&mut g, BEAR.name);
    let second = g.decide();
    assert_eq!(
        (second.prompt.purpose, second.player),
        (Purpose::Discard, g.them)
    );
    pick_named(&mut g, LAND.name);
    assert_eq!(plus_ones(&g, mine), 1);
    assert_eq!(plus_ones(&g, theirs), 0);
}

#[test]
fn learn_with_no_lesson_outside_the_game_offers_the_discard_and_nothing() {
    let mut g = game(NO_SIDEBOARD);
    g.give(g.me, BEAR.name, Zone::Hand);
    g.on_top(g.me, LAND.name);
    cast(&mut g, LEARNING.name);
    g.pass_both();
    let d = g.decide();
    assert_eq!(
        (d.kind, d.prompt.purpose),
        (DecisionKind::Mode, Purpose::Learn)
    );
    assert_eq!(numbers(&d), [Purpose::LEARN_REDRAW, Purpose::LEARN_NOTHING]);
    g.pick(Opt::Number(Purpose::LEARN_REDRAW));
    // The only card in hand is discarded without a question, then one is drawn.
    assert_eq!(count(&g, g.me, Zone::Hand), 1);
    let drawn = first_in_hand(&g, g.me);
    assert_eq!(g.s.definition_name(&g.t, drawn), LAND.name);
}

#[test]
fn learn_with_an_empty_hand_offers_the_lesson_and_nothing() {
    let mut g = game(SIDEBOARD);
    cast(&mut g, LEARNING.name);
    g.pass_both();
    let d = g.decide();
    assert_eq!(
        (d.kind, d.prompt.purpose),
        (DecisionKind::Mode, Purpose::Learn)
    );
    assert_eq!(numbers(&d), [Purpose::LEARN_LESSON, Purpose::LEARN_NOTHING]);
    g.pick(Opt::Number(Purpose::LEARN_LESSON));
    let wish = g.decide();
    assert_eq!(wish.prompt.purpose, Purpose::Wish, "{wish:?}");
    g.pick(Opt::Number(0));
    assert_eq!(count(&g, g.me, Zone::Hand), 1);
    let lesson = first_in_hand(&g, g.me);
    assert_eq!(g.s.definition_name(&g.t, lesson), LESSON.name);
}

#[test]
fn learn_with_nothing_to_do_asks_nothing() {
    let mut g = game(NO_SIDEBOARD);
    cast(&mut g, LEARNING.name);
    g.pass_both();
    assert_eq!(g.current().kind, DecisionKind::Priority);
    assert_eq!(count(&g, g.me, Zone::Hand), 0);
}

/// Casts the clash spell with `mine` and `theirs` on top of the two libraries (none for an
/// empty library), answers each top-or-bottom question with top, and returns how many cards
/// the caster drew for winning.
fn clash(mine: Option<&str>, theirs: Option<&str>) -> u32 {
    let mut g = game(NO_SIDEBOARD);
    if let Some(name) = mine {
        g.on_top(g.me, name);
    }
    match theirs {
        Some(name) => {
            g.on_top(g.them, name);
        }
        None => {
            for slot in crate::fixture_slots(g.s.zone(ZoneKey::Of(g.them, Zone::Library))) {
                g.s.move_object(
                    &mut crate::facade::replacement::event::Sink::off(),
                    slot,
                    Zone::Exile,
                    Place::Top,
                )
                .unwrap();
            }
        }
    }
    cast(&mut g, CLASH.name);
    g.pass_both();
    let mut asked = Vec::new();
    loop {
        let d = g.current();
        if d.prompt.purpose != Purpose::TopOrBottom {
            break;
        }
        asked.push(d.player);
        g.pick(Opt::Yes);
    }
    let expected: &[Seat] = if theirs.is_some() {
        &[g.me, g.them]
    } else {
        &[g.me]
    };
    assert_eq!(asked, expected, "each player with a revealed card chooses");
    count(&g, g.me, Zone::Hand)
}

#[test]
fn a_clash_of_equal_mana_values_has_no_winner() {
    assert_eq!(clash(Some(BEAR.name), Some(BEAR.name)), 0);
}

#[test]
fn the_greater_mana_value_wins_the_clash() {
    assert_eq!(clash(Some(ONE_DROP.name), Some(BEAR.name)), 1);
    assert_eq!(clash(Some(BEAR.name), Some(ONE_DROP.name)), 0);
}

#[test]
fn any_card_wins_a_clash_against_an_empty_library() {
    assert_eq!(clash(Some(ONE_DROP.name), None), 1);
}

#[test]
fn each_clashing_player_may_put_their_card_on_the_bottom() {
    let mut g = game(NO_SIDEBOARD);
    let mine = g.on_top(g.me, ONE_DROP.name);
    let theirs = g.on_top(g.them, BEAR.name);
    cast(&mut g, CLASH.name);
    g.pass_both();
    for player in [g.me, g.them] {
        let d = g.decide();
        assert_eq!((d.prompt.purpose, d.player), (Purpose::TopOrBottom, player));
        g.pick(Opt::No);
    }
    // The caster won and drew, from under the card that went to the bottom.
    assert_eq!(g.s.library(g.me).first().copied(), Some(mine));
    assert_eq!(g.s.library(g.them).first().copied(), Some(theirs));
    assert_ne!(g.s.library(g.them).last().copied(), Some(theirs));
}
