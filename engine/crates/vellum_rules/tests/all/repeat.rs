//! A process repeated after its first pass ([`Effect::Repeat`]), with test-only cards: at its
//! player's choice, asked before each further pass, or while a condition holds.

use vellum_card::ManaCost;
use vellum_card::prelude::{
    Ability, Amount, CardDef, Condition, Effect, Face, Filter, Players, Types, may_repeat,
    put_into_graveyard, repeat_while, return_to_hand, reveal, those, top_of_library, you,
};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::card::Purpose;
use crate::facade::ids::{Seat, Slot};
use crate::facade::state::{Zone, ZoneKey};
use crate::facade::{
    Answers, CardTable, Choice, Decision, DecisionKind, Decklist, Large, Layout, Observation, Opt,
    Outcome, Profile, Replay, Scratch, StallReason, Step, apply, next,
};

/// An instant of mana value `generic` that does `effect`. A `const fn` can't build the face
/// list: a slice of a value made from its arguments is no `static`.
macro_rules! spell {
    ($name:literal, $generic:literal, $effect:expr) => {
        CardDef {
            name: $name,
            shape: vellum_card::definition::Shape::Single,
            tokens: &[],
            faces: &[Face {
                cost: ManaCost::new($generic, [0; 6]),
                types: Types::INSTANT,
                abilities: &[Ability::spell().effect(&$effect)],
                has_mana_cost: true,
                ..Face::EMPTY
            }],
        }
    };
}

/// The top card of the library, revealed.
const TOP: Effect = reveal(top_of_library(&Players::You, 1));

/// "Reveal the top card of your library and put that card into your hand. You lose life
/// equal to its mana value. You may repeat this process any number of times."
static PROCESS: Effect = Effect::Sequence(&[
    TOP,
    return_to_hand(those()),
    Effect::LoseLife {
        player: you(),
        amount: Amount::ManaValue(those()),
    },
]);
static REPEATED: Effect = may_repeat(you(), &PROCESS);
static REPEATER: CardDef = spell!("Test Repeater", 0, REPEATED);

/// "Reveal the top card of your library. If it's a land card, put it into your graveyard and
/// repeat this process."
static TO_GRAVEYARD: Effect = put_into_graveyard(those());
static DIG: Effect = Effect::Sequence(&[
    TOP,
    Effect::If {
        condition: Condition::Is(those(), Filter::Types(Types::LAND)),
        then: &TO_GRAVEYARD,
        otherwise: None,
    },
]);
static WHILE_LANDS: Effect = repeat_while(you(), &DIG, &Condition::Did);
static DIGGER: CardDef = spell!("Test Digger", 0, WHILE_LANDS);

/// Spells of mana value two and three, whose own effect never matters.
static TWO: CardDef = spell!("Test Two", 2, Effect::NOTHING);
static THREE: CardDef = spell!("Test Three", 3, Effect::NOTHING);

static CARDS: CardTable = CardTable::new(&[&LAND, &REPEATER, &DIGGER, &TWO, &THREE]);

const DECK: &Decklist = &[
    (20, "Test Land"),
    (8, "Test Two"),
    (8, "Test Three"),
    (1, "Test Repeater"),
    (1, "Test Digger"),
];

/// Lands alone, with which a repeat loses no life however long it goes on.
const LANDS: &Decklist = &[(45, "Test Land"), (1, "Test Repeater")];

/// The cards of `player`'s hand.
fn hand(g: &Game, player: Seat) -> Vec<Slot> {
    g.s.zone(ZoneKey::Of(player, Zone::Hand))
        .sorted(|slot| slot)
}

/// Casts `spell` from `player`'s hand, its cost nothing, and lets it resolve.
fn cast_and_resolve(g: &mut Game, spell: Slot) {
    g.pick(cast(spell));
    g.pass_both();
}

/// The open question, which must be whether `player` repeats the process.
fn repeat_question(g: &mut Game, player: Seat) -> Decision {
    let d = g.decide();
    assert_eq!(d.prompt.purpose, Purpose::Repeat, "{d:?}");
    assert_eq!((d.kind, d.player), (DecisionKind::YesNo, player));
    d
}

/// The index of `opt` among the answers to `d`, in either layout.
fn answer<L: Layout>(d: &Decision<L>, opt: Opt<L>) -> Choice {
    (0..d.len())
        .map(|i| Choice(u16::try_from(i).unwrap()))
        .find(|&c| d.candidates.option(c) == Some(opt))
        .unwrap_or_else(|| panic!("{opt:?} not offered"))
}

#[test]
fn three_passes_put_three_cards_into_the_hand_for_the_sum_of_their_mana_values_in_life() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    let start = g.s.player(me).life();
    let spell = g.give(me, REPEATER.name, Zone::Hand);
    let land = g.on_top(me, LAND.name);
    let three = g.on_top(me, THREE.name);
    let two = g.on_top(me, TWO.name);
    cast_and_resolve(&mut g, spell);

    // The first pass is not asked about: the question comes after each card is seen.
    repeat_question(&mut g, me);
    assert!(g.is_paused());
    g.pick(Opt::Yes);
    repeat_question(&mut g, me);
    g.pick(Opt::Yes);
    repeat_question(&mut g, me);
    g.pick(Opt::No);

    let mut expected = vec![two, three, land];
    expected.sort_unstable();
    assert_eq!(hand(&g, me), expected);
    assert_eq!(g.s.player(me).life(), start - 5);
    assert_eq!(g.s.object(spell).zone(), Zone::Graveyard);
    assert_eq!(g.current().kind, DecisionKind::Priority);
}

#[test]
fn a_pass_that_takes_life_to_zero_goes_on_and_the_player_loses_after_the_spell() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let (me, them) = (g.me, g.them);
    g.s.board().set_life(me, 3);
    let spell = g.give(me, REPEATER.name, Zone::Hand);
    g.on_top(me, TWO.name);
    g.on_top(me, THREE.name);
    cast_and_resolve(&mut g, spell);

    // At 0 life the player is still asked, and may go on.
    repeat_question(&mut g, me);
    assert_eq!(g.s.outcome(), None);
    g.pick(Opt::Yes);
    repeat_question(&mut g, me);
    g.pick(Opt::No);

    assert_eq!(g.s.player(me).life(), -2);
    assert_eq!(hand(&g, me).len(), 2);
    assert_eq!(
        next(&mut g.s, &g.t, &mut g.x, &mut Replay),
        Step::Over(Outcome::Win(them))
    );
}

#[test]
fn the_loop_ends_without_a_question_when_the_library_runs_out() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    let spell = g.give(me, REPEATER.name, Zone::Hand);
    let kept = [g.on_top(me, LAND.name), g.on_top(me, LAND.name)];
    for slot in g.s.library(me).to_vec() {
        if !kept.contains(&slot) {
            let sink = &mut crate::facade::replacement::event::Sink::off();
            g.s.move_object(sink, slot, Zone::Exile, crate::facade::zone::Place::Top)
                .unwrap();
        }
    }
    cast_and_resolve(&mut g, spell);

    repeat_question(&mut g, me);
    g.pick(Opt::Yes);
    assert_eq!(g.current().kind, DecisionKind::Priority, "not asked again");
    assert!(g.s.library(me).is_empty());
    let mut expected = kept.to_vec();
    expected.sort_unstable();
    assert_eq!(hand(&g, me), expected);
}

#[test]
fn thirty_two_answers_fit_in_small_and_the_thirty_third_goes_on_in_large() {
    let mut g = Game::with(&CARDS, LANDS, Profile::EXACT);
    let me = g.me;
    let spell = g.give(me, REPEATER.name, Zone::Hand);
    let library = g.s.library(me).len();
    cast_and_resolve(&mut g, spell);
    for _ in 0..32 {
        repeat_question(&mut g, me);
        g.pick(Opt::Yes);
    }

    // The thirty-third answer has no place in `Small`'s record.
    let d = repeat_question(&mut g, me);
    let mut large = g.s.widen();
    apply(&mut g.s, &g.t, &mut g.x, &mut Replay, answer(&d, Opt::Yes));
    assert_eq!(g.s.outcome(), Some(Outcome::Stalled(StallReason::Capacity)));

    // `Large` replays the thirty-two passes as they were and goes on.
    let mut x = Scratch::<Large>::new();
    let decide = |large: &mut crate::facade::State<Large>, x: &mut Scratch<Large>| match next(
        large,
        &g.t,
        x,
        &mut Replay,
    ) {
        Step::Decide(d) => d,
        Step::Over(outcome) => panic!("the game ended: {outcome:?}"),
    };
    let d = decide(&mut large, &mut x);
    assert_eq!(d.prompt.purpose, Purpose::Repeat);
    apply(&mut large, &g.t, &mut x, &mut Replay, answer(&d, Opt::Yes));
    let d = decide(&mut large, &mut x);
    assert_eq!(d.prompt.purpose, Purpose::Repeat);
    apply(&mut large, &g.t, &mut x, &mut Replay, answer(&d, Opt::No));
    assert_eq!(decide(&mut large, &mut x).kind, DecisionKind::Priority);

    // The first pass and thirty-three more.
    assert_eq!(large.zone(ZoneKey::Of(me, Zone::Hand)).count(), 34);
    assert_eq!(large.library(me).len(), library - 34);
}

/// An inline answer source, as a rollout's seat is: it answers yes `yes` times and then no,
/// and counts the questions.
struct Inline {
    yes: usize,
    asked: usize,
}

impl Answers for Inline {
    fn inline(&self) -> bool {
        true
    }

    fn answer(&mut self, _: Observation<'_>, d: &Decision) -> Option<Choice> {
        assert_eq!(d.prompt.purpose, Purpose::Repeat);
        self.asked += 1;
        Some(answer(
            d,
            if self.asked > self.yes {
                Opt::No
            } else {
                Opt::Yes
            },
        ))
    }
}

#[test]
fn an_inline_seat_runs_the_process_once_for_each_pass() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    g.x = Scratch::recording();
    let spell = g.give(me, REPEATER.name, Zone::Hand);
    g.pick(cast(spell));
    let mut seat = Inline { yes: 3, asked: 0 };
    let copies = g.x.counts.state_copies;
    for _ in 0..2 {
        let Step::Decide(d) = next(&mut g.s, &g.t, &mut g.x, &mut seat) else {
            panic!("the game ended");
        };
        assert_eq!(d.kind, DecisionKind::Priority);
        apply(&mut g.s, &g.t, &mut g.x, &mut seat, Choice(0));
    }

    // Four passes, each asked after once, and four reveals: no pass was run again.
    assert_eq!(seat.asked, 4);
    assert_eq!(hand(&g, me).len(), 4);
    let reveals = (g.x.events.events().iter())
        .filter(|event| {
            matches!(
                event,
                crate::facade::replacement::event::Event::Reveal { .. }
            )
        })
        .count();
    assert_eq!(reveals, 4);
    assert_eq!(
        g.x.counts.state_copies, copies,
        "nothing was replayed on a copy"
    );
}

#[test]
fn a_process_repeated_while_a_condition_holds_is_not_asked_about() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    let spell = g.give(me, DIGGER.name, Zone::Hand);
    let two = g.on_top(me, TWO.name);
    let lands = [g.on_top(me, LAND.name), g.on_top(me, LAND.name)];
    cast_and_resolve(&mut g, spell);

    // Two lands go to the graveyard, and the spell revealed after them stops the loop.
    assert_eq!(g.current().kind, DecisionKind::Priority);
    for land in lands {
        assert_eq!(g.s.object(land).zone(), Zone::Graveyard);
    }
    assert_eq!(g.s.object(two).zone(), Zone::Library);
    assert!(g.s.knows(g.them, two), "the spell was revealed");
}
