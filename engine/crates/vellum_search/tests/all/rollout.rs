//! The softmax variant of the rollout policy and the greedy policy's Portable Hole rule, over
//! a test pairing and built positions.

use crate::common::pairing;
use vellum_cards::{CARDS, names};
use vellum_engine::card::Words;
use vellum_engine::rng::SplitMix64;
use vellum_engine::{
    Choice, Format, GameTable, Opt, Profile, Replay, Scratch, State, Step, TurnStep, apply, next,
    observe,
};
use vellum_scenario::prelude::{ME, Resolve};
use vellum_scenario::{Action, Live, P0, P1, Permanent, Scenario};
use vellum_search::{RolloutPolicy, Softmax, rollout, soft_rollout};

/// At a temperature near zero the softmax policy plays greedy's game.
#[test]
fn a_cold_softmax_is_greedy() {
    let t = pairing(0);
    let policy = RolloutPolicy::new(&t);
    let mut rng = SplitMix64::new(3);
    for seed in 0..4 {
        let start = State::new(&t, seed, Profile::SMART).unwrap();
        let mut x = Scratch::new();
        let greedy = rollout(&mut start.clone(), &t, &mut x, &policy);
        let mut soft = Softmax {
            rng: &mut rng,
            temperature: 1e-9,
        };
        let cold = soft_rollout(&mut start.clone(), &t, &mut x, &policy, &mut soft);
        assert_eq!(greedy, cold, "seed {seed}");
    }
}

/// Greedy casts Portable Hole only with something its enters trigger could exile: a
/// nonland permanent of the opponent's with mana value 2 or less. Deep Searcher, anchored to
/// greedy, once cast it onto a board of one land.
#[test]
fn greedy_holds_a_portable_hole_with_nothing_to_exile() {
    const HOLE: Scenario = Scenario::new("Portable Hole")
        .hand(P0, &[names::PORTABLE_HOLE])
        .permanents(P0, &[Permanent::new(names::PLAINS); 2]);
    // (the opponent's board, whether the enters trigger has something to exile)
    const BOARDS: [(&[Permanent], bool); 3] = [
        (&[], false),
        (&[Permanent::new(names::PLAINS)], false),
        (&[Permanent::new(names::GRIZZLY_BEARS)], true),
    ];
    let hole = CARDS.get(names::PORTABLE_HOLE).unwrap().faces[0].abilities[0].targets()[0];
    for (board, target) in BOARDS {
        let scenario = HOLE
            .permanents(P1, board)
            .at(4, P0, TurnStep::PrecombatMain);
        let mut live = Live::new(&CARDS, &scenario).unwrap();
        let Step::Decide(d) = live.position(Action::pass(P0)).unwrap() else {
            panic!("expected priority");
        };
        let t = live.table();
        let mut x = Scratch::new();
        let obs = observe(live.state(), t, &mut x, d.decider);
        let has_target = obs.battlefield().iter().any(|&slot| {
            obs.controller(slot) != d.player && obs.matches(t, &hole.filter, slot, &Words::NONE)
        });
        assert_eq!(has_target, target);
        let g = RolloutPolicy::new(t).choose(t, obs, &d);
        let casts_hole = live.name_of(&d, g) == Some(names::PORTABLE_HOLE);
        assert_eq!(casts_hole, target, "board {board:?}");
    }
}

/// In a shared-deck game, the rollout policy takes a free mulligan whenever it is offered and
/// the hand is not one it would keep, and takes a regular mulligan when no free one is offered.
#[test]
fn rollout_policy_takes_free_mulligan_when_offered_for_a_mulligan_hand() {
    let t = GameTable::new(Format::SHARED_DECK, &CARDS, [&[(80, names::ISLAND)], &[]]).unwrap();
    let policy = RolloutPolicy::new(&t);
    let mut s = State::new(&t, 3, Profile::SMART).unwrap();
    let mut x = Scratch::new();

    // Answer PlayOrDraw.
    let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
        panic!("expected PlayOrDraw");
    };
    let obs = observe(&s, &t, &mut x, d.decider);
    let c = policy.choose(&t, obs, &d);
    apply(&mut s, &t, &mut x, &mut Replay, c);

    // 7-land hand: policy does not keep and FreeMulligan is offered, so it chooses FreeMulligan.
    let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
        panic!("expected KeepOrMulligan");
    };
    let obs = observe(&s, &t, &mut x, d.decider);
    let c = policy.choose(&t, obs, &d);
    assert_eq!(d.candidates.option(c), Some(Opt::FreeMulligan));
}

/// The rollout spends only the energy that improves its sweep and finishes resolving it.
#[test]
fn rollout_pays_for_wrath_of_the_skies_once() {
    use vellum_engine::card::Purpose;
    use vellum_scenario::Live;
    use vellum_scenario::prelude::*;
    use vellum_search::rollout_to;

    const WRATH: &str = names::WRATH_OF_THE_SKIES;
    const BEARS: &str = names::GRIZZLY_BEARS;
    const BLADE: &str = names::HIRED_BLADE;
    const BEARS_ON_BOARD: &[Permanent] = &[Permanent::new(BEARS)];
    const SETUP: Scenario = Scenario::new("The rollout chooses how much energy to spend")
        .hand(P0, &[WRATH])
        .battlefield(
            P0,
            &[
                names::PLAINS,
                names::PLAINS,
                names::PLAINS,
                names::PLAINS,
                names::PLAINS,
                BLADE,
            ],
        )
        .battlefield(P1, &[names::ORNITHOPTER]);
    for (bears_controller, payment) in [(P0, 0), (P1, 2)] {
        let scenario = SETUP.permanents(bears_controller, BEARS_ON_BOARD);
        let mut live = Live::new(&CARDS, &scenario).unwrap();
        live.act(ME.casts(WRATH)).unwrap();
        live.act(ME.x(3)).unwrap();
        let mut inline_state = *live.state();
        live.act(Resolve).unwrap();

        let Step::Decide(decision) = live.position(ME.passes()).unwrap() else {
            panic!("the spell ended the game before asking for energy");
        };
        assert_eq!(decision.prompt.purpose, Purpose::PayAnyCounters);
        let table = live.table();
        let mut scratch = Scratch::new();
        let obs = observe(live.state(), table, &mut scratch, decision.decider);
        let policy = RolloutPolicy::new(table);
        let choice = policy.choose(table, obs, &decision);
        assert_eq!(
            decision.candidates.option(choice),
            Some(Opt::Number(payment))
        );
        let (_, answer) = live
            .picks(&decision)
            .into_iter()
            .find(|&(c, _)| c == choice)
            .unwrap();
        assert_eq!(
            rollout_to(&mut inline_state, table, &mut scratch, &policy, 2),
            None
        );
        assert_eq!(
            inline_state.player_counters_of(P0, CounterKind::Energy),
            3 - payment
        );
        assert!(inline_state.stack().is_empty());
        live.act(answer).unwrap();

        live.act(stack(0)).unwrap();
        live.act(ME.player_counters(CounterKind::Energy, 3 - u32::from(payment)))
            .unwrap();
        live.act(ME.controls(BLADE, 1)).unwrap();
        live.act(THEM.controls(names::ORNITHOPTER, 0)).unwrap();
        if bears_controller == P0 {
            live.act(ME.controls(BEARS, 1)).unwrap();
        } else {
            live.act(THEM.controls(BEARS, 0)).unwrap();
        }
    }
}

/// The default answer to each payment prompt must complete a spell that cannot spend mana.
#[test]
fn rollout_completes_a_delve_and_hybrid_convoke_payment() {
    use vellum_engine::card::Purpose::{Convoke, Delve};
    use vellum_engine::state::Pending;
    let scenario = vellum_cards::library::by_card()
        .find(|(name, _)| *name == names::HOGAAK_ARISEN_NECROPOLIS)
        .and_then(|(_, cases)| cases.first())
        .expect("a rules-library scenario for combined delve and convoke");
    let (t, mut s) = vellum_scenario::position(&CARDS, scenario).unwrap();
    s.set_profile(vellum_scenario::TRACED);
    let policy = RolloutPolicy::new(&t);
    let mut scratch = Scratch::new();
    let Step::Decide(d) = next(&mut s, &t, &mut scratch, &mut Replay) else {
        panic!("the game ended before the spell could be cast");
    };
    let answer = (0..d.len())
        .map(|i| Choice(u16::try_from(i).unwrap()))
        .find(|&i| {
            matches!(d.candidates.option(i), Some(Opt::Cast { slot, .. })
            if s.definition_name(&t, slot) == names::HOGAAK_ARISEN_NECROPOLIS)
        })
        .expect("the spell can be cast from its graveyard");
    apply(&mut s, &t, &mut scratch, &mut Replay, answer);

    let mut asked = Vec::new();
    for _ in 0..8 {
        if !matches!(s.pending(), Pending::Casting(_)) {
            assert_eq!(
                s.stack().last().map(|entry| t.def(entry.card()).name),
                Some(names::HOGAAK_ARISEN_NECROPOLIS),
            );
            assert_eq!(asked.first(), Some(&Delve));
            assert_eq!(asked.last(), Some(&Convoke));
            return;
        }
        let Step::Decide(d) = next(&mut s, &t, &mut scratch, &mut Replay) else {
            panic!("the game ended during payment");
        };
        asked.push(d.prompt.purpose);
        let obs = observe(&s, &t, &mut scratch, d.decider);
        let answer = policy.choose(&t, obs, &d);
        apply(&mut s, &t, &mut scratch, &mut Replay, answer);
    }
    panic!("rollout choices did not finish paying a fixed cost");
}

/// "You may cast spells from your hand without paying their mana costs.", on a test-only
/// enchantment, as Omniscience says it.
static FREE_FROM_HAND: vellum_engine::card::RuleChange =
    vellum_engine::card::RuleChange::cast_without_paying(
        vellum_engine::card::Players::You,
        vellum_engine::filter::Filter::Any,
        Some(vellum_engine::Zone::Hand),
    );

static OMNI: vellum_engine::card::CardDef = vellum_engine::card::CardDef {
    name: "Test Omni",
    shape: vellum_engine::card::CardShape::Single,
    tokens: &[],
    faces: &[vellum_engine::card::Face::EMPTY
        .cost(vellum_engine::card::ManaCost::NONE)
        .types(vellum_engine::card::Types::ENCHANTMENT)
        .abilities(&[vellum_engine::card::Ability::rule_change(&FREE_FROM_HAND)])],
};

/// Where the rule lets a spell in hand be cast free, the rollout policy never pays its mana
/// cost: greedy casts it free, and a hot softmax never draws the paid cast.
#[test]
fn the_rollout_policy_casts_free_where_it_may() {
    use std::sync::LazyLock;
    use vellum_engine::{CardTable, Seat, TurnStep, Zone};
    static TEST_CARDS: &[&vellum_engine::card::CardDef] = &[&OMNI];
    static WITH_OMNI: LazyLock<CardTable> =
        LazyLock::new(|| CardTable::overriding(&CARDS, TEST_CARDS));
    let deck = &[
        (1, OMNI.name),
        (4, names::PLAINS),
        (5, names::SAVANNAH_LIONS),
    ][..];
    let t = GameTable::new(Format::CONSTRUCTED, &WITH_OMNI, [deck, deck]).unwrap();
    let mut s: State = State::new(&t, 0, Profile::SMART).unwrap();
    s.board().begin_at(3, Seat::P0, TurnStep::PrecombatMain);
    let mut lions = 0;
    for slot in s.library(Seat::P0).to_vec() {
        let zone = match s.definition_name(&t, slot) {
            name if name == OMNI.name => Zone::Battlefield,
            names::PLAINS => Zone::Battlefield,
            names::SAVANNAH_LIONS if lions == 0 => {
                lions += 1;
                Zone::Hand
            }
            _ => continue,
        };
        s.board().place(slot, zone).unwrap();
    }
    let mut x = Scratch::new();
    let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
        panic!("the game ended");
    };
    let casts = |c: Choice| match d.candidates.option(c) {
        Some(Opt::Cast { costs, .. }) => Some(costs.is_free()),
        _ => None,
    };
    let offered: Vec<_> = (0..d.len())
        .filter_map(|i| casts(Choice(i as u16)))
        .collect();
    assert!(
        offered.contains(&true) && offered.contains(&false),
        "{offered:?}"
    );
    let policy = RolloutPolicy::new(&t);
    let obs = observe(&s, &t, &mut x, d.decider);
    assert_eq!(casts(policy.choose(&t, obs, &d)), Some(true));
    let mut rng = SplitMix64::new(5);
    for _ in 0..64 {
        let mut soft = Softmax {
            rng: &mut rng,
            temperature: 1e6,
        };
        let obs = observe(&s, &t, &mut x, d.decider);
        assert_ne!(
            casts(policy.choose_soft(&t, obs, &d, &mut soft)),
            Some(false)
        );
    }
}

/// `{B/P}` sorcery: "Draw a card."
static DRAW_ONE: vellum_engine::card::Effect = vellum_engine::card::Effect::Draw {
    player: vellum_engine::card::Players::You,
    count: vellum_engine::card::Amount::Fixed(1),
};

static PHYREXIAN_DRAW: vellum_engine::card::CardDef = vellum_engine::card::CardDef {
    name: "Test Phyrexian Draw",
    shape: vellum_engine::card::CardShape::Single,
    tokens: &[],
    faces: &[vellum_engine::card::Face::EMPTY
        .cost(vellum_engine::card::mana("{B/P}"))
        .types(vellum_engine::card::Types::SORCERY)
        .abilities(&[vellum_engine::card::Ability::spell().effect(&DRAW_ONE)])],
};

/// Artifact with `{B/P}: Draw a card.`
static PHYREXIAN_ARTIFACT: vellum_engine::card::CardDef =
    vellum_engine::card::CardDef {
        name: "Test Phyrexian Artifact",
        shape: vellum_engine::card::CardShape::Single,
        tokens: &[],
        faces: &[vellum_engine::card::Face::EMPTY
            .cost(vellum_engine::card::ManaCost::NONE)
            .types(vellum_engine::card::Types::ARTIFACT)
            .abilities(&[vellum_engine::card::Ability::activated(
                vellum_engine::card::Cost::mana(vellum_engine::card::mana("{B/P}")),
            )
            .effect(&DRAW_ONE)])],
    };

fn phyrexian_setup(
    life: i16,
    swamps: usize,
    hand_card: Option<&'static str>,
    bf_card: Option<&'static str>,
) -> (GameTable, State) {
    use std::sync::LazyLock;
    use vellum_engine::{CardTable, Seat, TurnStep, Zone};
    static TEST_CARDS: &[&vellum_engine::card::CardDef] = &[&PHYREXIAN_DRAW, &PHYREXIAN_ARTIFACT];
    static WITH_PHYREXIAN: LazyLock<CardTable> =
        LazyLock::new(|| CardTable::overriding(&CARDS, TEST_CARDS));
    let deck = &[
        (2, PHYREXIAN_DRAW.name),
        (2, PHYREXIAN_ARTIFACT.name),
        (6, names::SWAMP),
        (10, names::PLAINS),
    ][..];
    let t = GameTable::new(Format::CONSTRUCTED, &WITH_PHYREXIAN, [deck, deck]).unwrap();
    let mut s: State = State::new(&t, 0, Profile::SMART).unwrap();
    s.board().begin_at(3, Seat::P0, TurnStep::PrecombatMain);
    s.board().set_life(Seat::P0, life);
    let (mut placed_swamps, mut placed_hand, mut placed_bf) = (0, false, false);
    for slot in s.library(Seat::P0).to_vec() {
        let name = s.definition_name(&t, slot);
        let zone = if name == names::SWAMP && placed_swamps < swamps {
            placed_swamps += 1;
            Zone::Battlefield
        } else if Some(name) == hand_card && !placed_hand {
            placed_hand = true;
            Zone::Hand
        } else if Some(name) == bf_card && !placed_bf {
            placed_bf = true;
            Zone::Battlefield
        } else {
            continue;
        };
        s.board().place(slot, zone).unwrap();
    }
    (t, s)
}

/// At 2 life (or 7 life, where paying 2 leaves 5) with no mana source, the rollout policy
/// does not cast a Phyrexian spell, even under a hot softmax.
#[test]
fn rollout_policy_holds_phyrexian_cast_at_low_life() {
    for life in [2, 7] {
        let (t, mut s) = phyrexian_setup(life, 0, Some(PHYREXIAN_DRAW.name), None);
        let mut x = Scratch::new();
        let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
            panic!("the game ended");
        };
        let is_cast = |c: Choice| matches!(d.candidates.option(c), Some(Opt::Cast { .. }));
        assert!(
            (0..d.len()).any(|i| is_cast(Choice(i as u16))),
            "life {life}: cast should be legal"
        );
        let policy = RolloutPolicy::new(&t);
        let obs = observe(&s, &t, &mut x, d.decider);
        assert_eq!(
            d.candidates.option(policy.choose(&t, obs, &d)),
            Some(Opt::Pass),
            "life {life}: should pass instead of paying life down to five or less"
        );
        let mut rng = SplitMix64::new(7);
        let mut soft = Softmax {
            rng: &mut rng,
            temperature: 1e6,
        };
        for _ in 0..32 {
            let obs = observe(&s, &t, &mut x, d.decider);
            assert!(!is_cast(policy.choose_soft(&t, obs, &d, &mut soft)));
        }
    }
}

/// At 20 life with no mana source, the rollout policy casts the Phyrexian spell and pays 2 life.
#[test]
fn rollout_policy_casts_phyrexian_and_pays_life_at_twenty() {
    use vellum_engine::{Number as _, Seat};
    let (t, mut s) = phyrexian_setup(20, 0, Some(PHYREXIAN_DRAW.name), None);
    let policy = RolloutPolicy::new(&t);
    let mut x = Scratch::new();
    let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
        panic!("the game ended");
    };
    let obs = observe(&s, &t, &mut x, d.decider);
    let c = policy.choose(&t, obs, &d);
    assert!(matches!(d.candidates.option(c), Some(Opt::Cast { .. })));
    apply(&mut s, &t, &mut x, &mut Replay, c);
    // Advance through any casting sub-decisions until the spell is on the stack or resolved.
    while let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) {
        if d.kind == vellum_engine::DecisionKind::Priority {
            break;
        }
        let obs = observe(&s, &t, &mut x, d.decider);
        let c = policy.choose(&t, obs, &d);
        apply(&mut s, &t, &mut x, &mut Replay, c);
    }
    assert_eq!(s.player(Seat::P0).life().to_i64(), 18);
}

/// With the mana available, the rollout policy casts the Phyrexian spell and pays no life,
/// even at 2 life.
#[test]
fn rollout_policy_pays_mana_for_phyrexian_when_available() {
    use vellum_engine::{Number as _, Seat};
    for life in [20, 2] {
        let (t, mut s) = phyrexian_setup(life, 1, Some(PHYREXIAN_DRAW.name), None);
        let policy = RolloutPolicy::new(&t);
        let mut x = Scratch::new();
        let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
            panic!("the game ended");
        };
        let obs = observe(&s, &t, &mut x, d.decider);
        let c = policy.choose(&t, obs, &d);
        assert!(
            matches!(d.candidates.option(c), Some(Opt::Cast { .. })),
            "life {life}: should cast with mana"
        );
        apply(&mut s, &t, &mut x, &mut Replay, c);
        while let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) {
            if d.kind == vellum_engine::DecisionKind::Priority {
                break;
            }
            let obs = observe(&s, &t, &mut x, d.decider);
            let c = policy.choose(&t, obs, &d);
            apply(&mut s, &t, &mut x, &mut Replay, c);
        }
        assert_eq!(
            s.player(Seat::P0).life().to_i64(),
            i64::from(life),
            "life {life}: should pay no life when mana is available"
        );
    }
}

/// At 2 life with no mana source, the rollout policy does not activate a Phyrexian ability;
/// at 20 life it activates and pays 2 life.
#[test]
fn rollout_policy_holds_phyrexian_activation_at_low_life() {
    use vellum_engine::{Number as _, Seat};
    let (t, mut s) = phyrexian_setup(2, 0, None, Some(PHYREXIAN_ARTIFACT.name));
    let policy = RolloutPolicy::new(&t);
    let mut x = Scratch::new();
    let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
        panic!("the game ended");
    };
    assert!(
        (0..d.len()).any(|i| matches!(
            d.candidates.option(Choice(i as u16)),
            Some(Opt::Activate { .. })
        )),
        "activation should be legal at 2 life"
    );
    let obs = observe(&s, &t, &mut x, d.decider);
    assert_eq!(
        d.candidates.option(policy.choose(&t, obs, &d)),
        Some(Opt::Pass)
    );

    let (t, mut s) = phyrexian_setup(20, 0, None, Some(PHYREXIAN_ARTIFACT.name));
    let policy = RolloutPolicy::new(&t);
    let mut x = Scratch::new();
    let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
        panic!("the game ended");
    };
    let obs = observe(&s, &t, &mut x, d.decider);
    let c = policy.choose(&t, obs, &d);
    assert!(matches!(d.candidates.option(c), Some(Opt::Activate { .. })));
    apply(&mut s, &t, &mut x, &mut Replay, c);
    while let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) {
        if d.kind == vellum_engine::DecisionKind::Priority {
            break;
        }
        let obs = observe(&s, &t, &mut x, d.decider);
        let c = policy.choose(&t, obs, &d);
        apply(&mut s, &t, &mut x, &mut Replay, c);
    }
    assert_eq!(s.player(Seat::P0).life().to_i64(), 18);
}

#[test]
fn a_free_venture_loop_drains_or_completes_tomb_before_decking() {
    use std::sync::LazyLock;
    use vellum_engine::{CardTable, Seat, TurnStep, Zone};

    static TEST_CARDS: &[&vellum_engine::card::CardDef] = &[&OMNI];
    static WITH_OMNI: LazyLock<CardTable> =
        LazyLock::new(|| CardTable::overriding(&CARDS, TEST_CARDS));
    for (lands, drains) in [(32, true), (8, false)] {
        let deck = &[
            (1, OMNI.name),
            (1, names::ACERERAK_THE_ARCHLICH),
            (lands, names::PLAINS),
        ];
        let t = GameTable::new(Format::CONSTRUCTED, &WITH_OMNI, [deck, deck]).unwrap();
        let mut s: State = State::new(&t, 0, Profile::SMART).unwrap();
        s.board().begin_at(3, Seat::P0, TurnStep::PrecombatMain);
        for slot in s.library(Seat::P0).to_vec() {
            let zone = match s.definition_name(&t, slot) {
                name if name == OMNI.name => Zone::Battlefield,
                names::ACERERAK_THE_ARCHLICH => Zone::Hand,
                _ => continue,
            };
            s.board().place(slot, zone).unwrap();
        }

        let tomb = t.dungeon_named(names::TOMB_OF_ANNIHILATION).unwrap();
        let mut x = Scratch::new();
        let policy = RolloutPolicy::new(&t);
        let mut finished = false;
        for _ in 0..400 {
            let step = next(&mut s, &t, &mut x, &mut Replay);
            if s.player(Seat::P1).life() <= 0 {
                assert!(drains);
                assert!(s.dungeon_place(Seat::P0).completed() > 0);
                finished = true;
                break;
            }
            if s.battlefield().iter().any(|&slot| {
                s.controller(slot) == Seat::P0
                    && s.definition_name(&t, slot) == names::ACERERAK_THE_ARCHLICH
            }) && s.stack().is_empty()
                && s.triggers().is_empty()
                && s.dungeon_place(Seat::P0).has_completed(tomb)
            {
                assert!(!drains);
                finished = true;
                break;
            }
            let Step::Decide(d) = step else {
                panic!(
                    "the game ended before the dungeon policy finished: {step:?},                      starting lands {lands}, turn {}, life {:?}, library {}, dungeon {:?}",
                    s.turn().number(),
                    [Seat::P0, Seat::P1].map(|p| s.player(p).life()),
                    s.library(Seat::P0).len(),
                    s.dungeon_place(Seat::P0),
                );
            };
            let choice = policy.choose(&t, observe(&s, &t, &mut x, d.decider), &d);
            apply(&mut s, &t, &mut x, &mut Replay, choice);
        }
        assert!(
            finished,
            "free venture loop exceeded its decision allowance"
        );
        assert!(!s.library(Seat::P0).is_empty());
    }
}

/// The rollout proliferates onto the opponent with poison counters and not onto the
/// opponent's creature with a +1/+1 counter, then ends the choice: the default, the end
/// first, would never proliferate.
#[test]
fn rollout_proliferates_onto_a_poisoned_opponent_and_not_their_creature() {
    use vellum_engine::card::Purpose;
    use vellum_scenario::Live;
    use vellum_scenario::prelude::*;

    const CONTAMINATOR: &str = names::BLOATED_CONTAMINATOR;
    const LIONS: &str = names::SAVANNAH_LIONS;
    const SETUP: Scenario = Scenario::new("The rollout proliferates")
        .permanents(P0, &[Permanent::new(CONTAMINATOR)])
        .permanents(
            P1,
            &[Permanent::new(LIONS).counters(CounterKind::PlusOne, 1)],
        )
        .player_counters(
            P1,
            &[Counters {
                kind: CounterKind::Poison,
                count: 1,
            }],
        )
        .library(P0, &[names::ISLAND])
        .library(P1, &[names::ISLAND]);
    let mut live = Live::new(&CARDS, &SETUP).unwrap();
    live.act(advance_to(1, TurnStep::BeginningOfCombat))
        .unwrap();
    live.act(ME.passes()).unwrap();
    live.act(ME.attacks_with(CONTAMINATOR)).unwrap();
    live.act(THEM.answers(DecisionKind::Blocker, Pick::Done))
        .unwrap();
    live.act(advance_to(1, TurnStep::CombatDamage)).unwrap();
    live.act(Resolve).unwrap();
    let mut scratch = Scratch::new();
    let mut wanted = [Opt::Player(P1), Opt::Done].into_iter();
    while let Step::Decide(decision) = live.position(ME.passes()).unwrap()
        && decision.prompt.purpose == Purpose::Proliferate
    {
        let table = live.table();
        let obs = observe(live.state(), table, &mut scratch, decision.decider);
        let choice = RolloutPolicy::new(table).choose(table, obs, &decision);
        assert_eq!(decision.candidates.option(choice), wanted.next());
        let (_, answer) = live
            .picks(&decision)
            .into_iter()
            .find(|&(c, _)| c == choice)
            .unwrap();
        live.act(answer).unwrap();
    }
    assert_eq!(wanted.next(), None, "the rollout asked both picks");
    live.act(THEM.player_counters(CounterKind::Poison, 3))
        .unwrap();
    live.act(THEM.counters(LIONS, CounterKind::PlusOne, 1))
        .unwrap();
}

/// A backup trigger, which puts a +1/+1 counter on "target creature", is aimed at a creature
/// of the rollout seat's own and not at the opponent's, which the policy's reading of counters
/// as a benefit gives without a rule of its own for backup. The opponent's Dandân is the most
/// valuable creature on either side, so a choice by value alone would pick it.
#[test]
fn a_backup_trigger_targets_the_rollout_seats_own_creature() {
    const BACKUP: Scenario = Scenario::new("Fearless Skald with a creature on each side")
        .hand(P0, &[names::FEARLESS_SKALD])
        .battlefield(
            P0,
            &[
                names::GRIZZLY_BEARS,
                names::MOUNTAIN,
                names::MOUNTAIN,
                names::MOUNTAIN,
                names::MOUNTAIN,
                names::MOUNTAIN,
            ],
        )
        .battlefield(P1, &[names::DANDAN]);
    let mut live = Live::new(&CARDS, &BACKUP).unwrap();
    live.act(ME.casts(names::FEARLESS_SKALD)).unwrap();
    live.act(Resolve).unwrap();
    let Step::Decide(d) = live.position(ME.targets(names::GRIZZLY_BEARS)).unwrap() else {
        panic!("the backup trigger asks for its target");
    };
    assert_eq!(
        d.prompt.purpose,
        vellum_engine::card::Purpose::Target,
        "{d:?}"
    );
    let t = live.table();
    let mut x = Scratch::new();
    let c = RolloutPolicy::new(t).choose(t, observe(live.state(), t, &mut x, d.decider), &d);
    let chosen = live.name_of(&d, c);
    assert_ne!(
        chosen,
        Some(names::DANDAN),
        "the opponent's creature was chosen"
    );
    assert!(chosen.is_some(), "a creature of its own was chosen");
}
