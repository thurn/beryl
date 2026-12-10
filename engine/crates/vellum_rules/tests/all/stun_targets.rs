//! A reflexive triggered ability that carries a count ([`Effect::Reflexive`]'s `carrying`;
//! CR 603.12) and chooses "up to that many" targets ([`TargetSpec::up_to_carried`]): a
//! test-only instant with Seasoned Cryomancer's "Draw two cards, then discard two cards. When
//! you discard one or more nonland cards this way, tap up to that many target creatures and
//! put a stun counter on each of them", which also gains its caster life equal to the count
//! the reflexive ability carries, so a test can read that count as it resolves.

use vellum_card::effect::build::{
    add_counters, discard, draw, reflexive_carrying, sequence, target, you,
};
use vellum_card::filter::Filter;
use vellum_card::target::{TargetKind, TargetSpec};
use vellum_card::{
    Ability, Amount, CardDef, Comparison, Condition, CounterKind, Effect, Face, Objects, Trigger,
    Types,
};

use super::LAND;
use super::cast::{BEAR, Game, cast};
use crate::facade::decision::DecisionKind;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::Sink;
use crate::facade::state::{TurnStep, Zone};
use crate::facade::zone::Place;
use crate::facade::{CardTable, Choice, Decklist, Opt, Profile};
use vellum_card::Purpose;

/// The nonland cards the discard discarded.
const NONLAND_DISCARDED: Objects =
    Objects::Matching(&Objects::Those, Filter::Not(&Filter::Types(Types::LAND)));

/// "Draw two cards, then discard two cards. When you discard one or more nonland cards this
/// way, tap up to that many target creatures, put a stun counter on each of them, and you gain
/// that much life."
static LOOTER: CardDef = CardDef {
    name: "Test Stun Looter",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[
            Ability::spell().effect(&sequence(&[
                draw(you(), 2),
                discard(you(), 2),
                reflexive_carrying(
                    Condition::Compare(
                        Amount::Count(&NONLAND_DISCARDED),
                        Comparison::AtLeast,
                        Amount::Fixed(1),
                    ),
                    1,
                    &Amount::Count(&NONLAND_DISCARDED),
                ),
            ])),
            Ability::triggered(&Trigger::REFLEXIVE)
                .target(&TargetSpec::up_to_carried(
                    TargetKind::Permanent,
                    Filter::Types(Types::CREATURE),
                ))
                .effect(&sequence(&[
                    Effect::Tap(target()),
                    add_counters(target(), CounterKind::Stun, 1),
                    Effect::GainLife {
                        player: you(),
                        amount: Amount::Carried,
                    },
                ])),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &BEAR, &LOOTER]);
const DECK: &Decklist = &[
    (20, "Test Land"),
    (16, "Test Bear"),
    (4, "Test Stun Looter"),
];

/// A game in the starting player's precombat main phase, with the looter in their hand,
/// three of the opponent's Bears on the battlefield, and `draws` on top of their library.
fn game(draws: [&str; 2]) -> (Game, Slot, [Slot; 3]) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let looter = g.give(g.me, LOOTER.name, Zone::Hand);
    let bears = [(); 3].map(|()| g.give(g.them, BEAR.name, Zone::Battlefield));
    // Bears alike would be one choice (`engine::collapse`), so each gets its own number of
    // +1/+1 counters.
    for (n, &bear) in bears.iter().enumerate() {
        let n = u8::try_from(n).unwrap();
        g.s.board()
            .set_counters(bear, CounterKind::PlusOne, n)
            .unwrap();
    }
    for name in draws.iter().rev() {
        g.on_top(g.me, name);
    }
    (g, looter, bears)
}

/// Casts the looter and lets it resolve, discarding the two cards it drew (the hand holds
/// only those), and stops at the next decision: the reflexive
/// ability's target count, or priority if it did not trigger.
fn loot(g: &mut Game, looter: Slot) {
    g.pick(cast(looter));
    g.pass_both();
    while g.current().prompt.purpose == Purpose::Discard {
        g.choose(Choice(0));
    }
    assert_eq!(g.s.hand_size(g.me), 0, "both drawn cards are discarded");
}

/// The numbers of targets the open target-count decision offers.
fn counts(g: &mut Game) -> Vec<u8> {
    let d = g.current();
    assert_eq!(d.kind, DecisionKind::TargetCount, "{d:?}");
    (0..d.len())
        .filter_map(|i| match d.candidates.option(Choice(i as u16)) {
            Some(Opt::Number(n)) => Some(n),
            _ => None,
        })
        .collect()
}

fn life(g: &Game) -> i64 {
    i64::from(g.s.player(g.me).life())
}

#[test]
fn discarding_two_lands_triggers_nothing() {
    let (mut g, looter, bears) = game(["Test Land", "Test Land"]);
    loot(&mut g, looter);
    assert_eq!(g.s.graveyard(g.me).len(), 3, "two lands and the looter");
    assert!(g.s.stack().is_empty());
    assert!(g.s.triggers().is_empty());
    assert_eq!(g.decide().kind, DecisionKind::Priority);
    assert!(bears.iter().all(|&bear| !g.s.object(bear).is_tapped()));
}

#[test]
fn one_nonland_card_discarded_allows_up_to_one_target() {
    let (mut g, looter, bears) = game(["Test Land", "Test Bear"]);
    let before = life(&g);
    loot(&mut g, looter);
    assert_eq!(counts(&mut g), [0, 1]);
    g.pick(Opt::Number(1));
    g.pick_object(bears[0]);
    g.pass_both();
    assert!(g.s.object(bears[0]).is_tapped());
    assert_eq!(g.s.counters_of(bears[0], CounterKind::Stun), 1);
    assert!(!g.s.object(bears[1]).is_tapped());
    assert_eq!(life(&g), before + 1);
}

#[test]
fn two_nonland_cards_allow_up_to_two_targets_and_none_is_legal() {
    let (mut g, looter, bears) = game(["Test Bear", "Test Bear"]);
    loot(&mut g, looter);
    assert_eq!(counts(&mut g), [0, 1, 2]);
    g.pick(Opt::Number(2));
    g.pick_object(bears[0]);
    g.pick_object(bears[2]);
    g.pass_both();
    for (bear, stunned) in bears.into_iter().zip([true, false, true]) {
        assert_eq!(g.s.object(bear).is_tapped(), stunned);
        assert_eq!(g.s.counters_of(bear, CounterKind::Stun), u8::from(stunned));
    }

    let (mut g, looter, bears) = game(["Test Bear", "Test Bear"]);
    let before = life(&g);
    loot(&mut g, looter);
    g.pick(Opt::Number(0));
    let d = g.current();
    assert_eq!(
        d.kind,
        DecisionKind::Priority,
        "no target is chosen after none: {d:?}"
    );
    g.pass_both();
    assert!(bears.iter().all(|&bear| !g.s.object(bear).is_tapped()));
    assert_eq!(life(&g), before + 2, "it still resolves with no target");
}

/// The count is settled as the reflexive ability triggers (see CR 608.2h): the discarded cards
/// leaving the graveyard before it resolves change neither its targets nor what it carries.
#[test]
fn the_count_is_fixed_when_the_reflexive_ability_triggers() {
    let (mut g, looter, bears) = game(["Test Bear", "Test Bear"]);
    let before = life(&g);
    loot(&mut g, looter);
    g.pick(Opt::Number(2));
    g.pick_object(bears[0]);
    g.pick_object(bears[1]);
    for card in g.s.graveyard(g.me).to_vec() {
        g.s.move_object(&mut Sink::off(), card, Zone::Exile, Place::Top)
            .unwrap();
    }
    g.pass_both();
    assert!(g.s.object(bears[0]).is_tapped() && g.s.object(bears[1]).is_tapped());
    assert_eq!(life(&g), before + 2);
}

/// A creature the ability stunned stays tapped through its controller's next untap step,
/// losing the counter there, and untaps in the one after (CR 122.1d).
#[test]
fn a_creature_it_stuns_untaps_on_its_second_untap_step() {
    let (mut g, looter, bears) = game(["Test Land", "Test Bear"]);
    loot(&mut g, looter);
    g.pick(Opt::Number(1));
    g.pick_object(bears[0]);
    g.pass_both();
    let (me, them) = (g.me, g.them);
    let stun = |g: &Game| {
        (
            g.s.object(bears[0]).is_tapped(),
            g.s.counters_of(bears[0], CounterKind::Stun),
        )
    };
    super::hexproof_stun::advance(&mut g, them, TurnStep::PrecombatMain);
    assert_eq!(
        stun(&g),
        (true, 0),
        "the first untap step removes the counter"
    );
    super::hexproof_stun::advance(&mut g, me, TurnStep::PrecombatMain);
    super::hexproof_stun::advance(&mut g, them, TurnStep::PrecombatMain);
    assert_eq!(stun(&g), (false, 0), "the second untaps it");
}
