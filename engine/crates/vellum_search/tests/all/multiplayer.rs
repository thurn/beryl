//! Search in a game of more than two players: one value per seat (max-n). A finished game
//! scores 1 for its winner, and a draw an even share for each player still in it; a cutoff's
//! evaluation is a softmax over the players' linear scores, which for two players is the
//! logistic function the weights were fitted for; and the long-think searcher answers a
//! decision of a four- and a six-seat game. In hand-built four-seat positions the greedy agent
//! and the champion attack the opponent they can kill, else the one who threatens most, aim a
//! "target opponent" spell at that one, and block only for the creatures attacking them.

use vellum_cards::{CARDS, names};
use vellum_engine::rng::SplitMix64;
use vellum_engine::{
    Choice, Decision, DecisionKind, Decklist, Format, GameTable, Large, LargeSlot, Observation,
    Opt, Outcome, PlayerSet, Profile, Replay, Scratch, Seat, SlotId, State, Step, TurnStep, Zone,
    ZoneKey, apply, next, observe, rederive,
};
use vellum_search::{
    APP_OPPONENT, Agent, AgentDecision, CardValues, FEATURES, Features, GreedyAgent, LongSearch,
    Settings, WEIGHTS, linear, outcome_values, sigmoid, softmax, threat,
};

/// For two players the softmax of their linear scores is the logistic function of the
/// difference between their features, so a game of two scores as it did before games seated
/// more players.
#[test]
fn two_player_softmax_is_the_sigmoid_of_the_difference() {
    let mut rng = SplitMix64::new(7);
    let mut feature = || (rng.next_u64() >> 11) as f64 / (1u64 << 53) as f64 * 60.0 - 20.0;
    let both = PlayerSet::of([Seat::P0, Seat::P1]);
    for _ in 0..1_000 {
        let a = Features(std::array::from_fn(|_| feature()));
        let b = Features(std::array::from_fn(|_| feature()));
        let mut scores = [0.0; Seat::MAX];
        scores[0] = linear(&a, &WEIGHTS);
        scores[1] = linear(&b, &WEIGHTS);
        let soft = softmax(&scores, both);
        let logit: f64 = (0..FEATURES).map(|i| WEIGHTS[i] * (a.0[i] - b.0[i])).sum();
        assert!((soft[0] - sigmoid(logit)).abs() < 1e-6, "{a:?} {b:?}");
        assert!((soft[1] - sigmoid(-logit)).abs() < 1e-6);
        assert!(soft[2..].iter().all(|&v| v == 0.0));
    }
}

/// A win scores 1 for the winner and 0 for everyone else; a draw scores an even share for
/// each player still in the game and 0 for one who left.
#[test]
fn four_seat_outcomes_score_per_player() {
    let four = PlayerSet::of(Seat::ALL[..4].iter().copied());
    let win = outcome_values(Outcome::Win(Seat::P0), four);
    assert_eq!(win[..4], [1.0, 0.0, 0.0, 0.0]);
    let three = four.without(Seat::P3);
    let draw = outcome_values(Outcome::Draw, three);
    let third = 1.0 / 3.0;
    assert_eq!(draw[..4], [third, third, third, 0.0]);
    let both = outcome_values(Outcome::Draw, PlayerSet::of([Seat::P0, Seat::P1]));
    assert_eq!(both[..2], [0.5, 0.5]);
}

/// Forests, Memnites and Ornithopters: creatures that cost nothing, so no mana ability is ever
/// activated, since the stack cannot yet record an ability controlled by the third seat or
/// later.
const FREE: &Decklist = &[
    (20, names::FOREST),
    (20, names::MEMNITE),
    (20, names::ORNITHOPTER),
];

/// The long-think searcher answers a decision of a game of `seats` decks with a legal choice,
/// at a small budget, for a family that evaluates a cutoff and one that plays each leaf out.
fn searches_a_pod(seats: usize) {
    let decks: Vec<&Decklist> = vec![FREE; seats];
    let sideboards: Vec<&Decklist> = vec![&[]; seats];
    let t = GameTable::for_seats(Format::CONSTRUCTED, &CARDS, &decks, &sideboards).unwrap();
    let mut s = State::<Large>::deal(&t, 11, Profile::SMART).unwrap();
    let mut x = Scratch::<Large>::new();
    // Greedy plays every seat until a decision on the third turn or later offers more than
    // two choices.
    let mut greedy = GreedyAgent::new(&t);
    let d = loop {
        match next(&mut s, &t, &mut x, &mut Replay) {
            Step::Over(outcome) => panic!("the game ended: {outcome:?}"),
            Step::Decide(d) if d.len() > 2 && s.turn().number() >= 3 => break d,
            Step::Decide(d) => {
                let c = greedy.choose(observe(&s, &t, &mut x, d.decider), &d, AgentDecision(0));
                apply(&mut s, &t, &mut x, &mut Replay, c);
            }
        }
    };
    for family in ["pimc2/hidden/cut1/tuned", "ismcts2/hidden/rollout/tuned"] {
        let settings = Settings {
            family: family.parse().unwrap(),
            work: 20_000,
            threads: 1,
            miniature: None,
        };
        let mut agent = LongSearch::<Large>::new(&t, settings, 3);
        let mut x = Scratch::<Large>::new();
        let c = agent.choose(observe(&s, &t, &mut x, d.decider), &d, AgentDecision(0));
        assert!(usize::from(c.index()) < d.len(), "{family}: {c:?}");
    }
}

#[test]
fn long_search_answers_a_four_seat_game() {
    searches_a_pod(4);
}

#[test]
fn long_search_answers_a_six_seat_game() {
    searches_a_pod(6);
}

/// The cards of the hand-built four-seat positions below.
const POD: &Decklist = &[
    (10, names::SWAMP),
    (4, names::HILL_GIANT),
    (4, names::CRAW_WURM),
    (4, names::MEMNITE),
    (2, names::CRUEL_EDICT),
];

/// A four-seat game at P0's precombat main phase on turn 3, P0 holding priority, with no
/// permanent on the battlefield.
fn pod() -> (GameTable, State<Large>) {
    let decks = vec![POD; 4];
    let sideboards: Vec<&Decklist> = vec![&[]; 4];
    let t = GameTable::for_seats(Format::CONSTRUCTED, &CARDS, &decks, &sideboards).unwrap();
    let mut s = State::<Large>::deal(&t, 5, Profile::EXACT).unwrap();
    s.board().begin_at(3, Seat::P0, TurnStep::PrecombatMain);
    (t, s)
}

/// Puts a card named `name` of `owner`'s from their library or hand into `zone`.
fn put(t: &GameTable, s: &mut State<Large>, owner: Seat, name: &str, zone: Zone) -> LargeSlot {
    let slot = (s.library(owner).iter().copied())
        .chain({
            let hand = s.zone(ZoneKey::Of(owner, Zone::Hand));
            <LargeSlot as SlotId>::all().filter(move |&slot| hand.contains(slot))
        })
        .find(|&slot| s.definition_name(t, slot) == name)
        .expect("a card of that name");
    s.board().place(slot, zone).unwrap();
    rederive(s, t).unwrap();
    slot
}

fn set_life(s: &mut State<Large>, player: Seat, life: i32) {
    s.board().set_life(player, life.into());
}

/// The next decision, which must come before the game ends.
fn decide(t: &GameTable, s: &mut State<Large>, x: &mut Scratch<Large>) -> Decision<Large> {
    match next(s, t, x, &mut Replay) {
        Step::Decide(d) => d,
        Step::Over(o) => panic!("the game ended: {o:?}"),
    }
}

/// Answers `d` with the option `opt`.
fn pick(
    t: &GameTable,
    s: &mut State<Large>,
    x: &mut Scratch<Large>,
    d: &Decision<Large>,
    opt: Opt<Large>,
) {
    let i = (0..d.len() as u16)
        .find(|&i| d.candidates.option(Choice(i)) == Some(opt))
        .unwrap_or_else(|| panic!("{opt:?} not offered in {d:?}"));
    apply(s, t, x, &mut Replay, Choice(i));
}

/// The champion's family at a small budget on one thread, and the greedy agent.
fn agents(t: &GameTable) -> Vec<(&'static str, Box<dyn Agent<Large>>)> {
    let settings = Settings {
        family: APP_OPPONENT,
        work: 300_000,
        threads: 1,
        miniature: None,
    };
    vec![
        ("greedy", Box::new(GreedyAgent::new(t))),
        (
            "champion",
            Box::new(LongSearch::<Large>::new(t, settings, 3)),
        ),
    ]
}

/// The player each agent sends P0's one Hill Giant at, from the position `setup` builds:
/// the agent declares the attacker and then aims it.
fn attacked_by_each(setup: impl Fn(&GameTable, &mut State<Large>)) -> Vec<(&'static str, Seat)> {
    let (t, base) = pod();
    let mut out = Vec::new();
    for (name, mut agent) in agents(&t) {
        let mut s = base.clone();
        let giant = put(&t, &mut s, Seat::P0, names::HILL_GIANT, Zone::Battlefield);
        setup(&t, &mut s);
        let mut x = Scratch::<Large>::new();
        let mut asked = 0;
        let target = loop {
            let d = decide(&t, &mut s, &mut x);
            if d.kind == DecisionKind::Priority && d.player == Seat::P0 && asked == 0 {
                pick(&t, &mut s, &mut x, &d, Opt::Pass);
                continue;
            }
            assert_eq!(d.player, Seat::P0, "{name}: {d:?}");
            asked += 1;
            let c = agent.choose(observe(&s, &t, &mut x, d.decider), &d, AgentDecision(asked));
            let chosen = d.candidates.option(c);
            if d.kind == DecisionKind::AttackTarget {
                match chosen {
                    Some(Opt::AttackPlayer(p)) => break p,
                    other => panic!("{name} aimed at {other:?}"),
                }
            }
            assert_eq!(d.kind, DecisionKind::Attacker, "{name}: {d:?}");
            assert_eq!(chosen, Some(Opt::attack(giant)), "{name} did not attack");
            apply(&mut s, &t, &mut x, &mut Replay, c);
        };
        out.push((name, target));
    }
    out
}

/// Of two opponents at 40 life and one at 3, both attack the one the Hill Giant kills.
#[test]
fn attacks_the_opponent_it_can_kill() {
    let aims = attacked_by_each(|_, s| {
        set_life(s, Seat::P1, 40);
        set_life(s, Seat::P2, 3);
        set_life(s, Seat::P3, 40);
    });
    assert_eq!(aims, [("greedy", Seat::P2), ("champion", Seat::P2)]);
}

/// With no opponent in reach of a kill, both attack the one who threatens most: P3, at the
/// highest life.
#[test]
fn attacks_the_threat_leader_without_a_kill() {
    let aims = attacked_by_each(|_, s| {
        set_life(s, Seat::P1, 20);
        set_life(s, Seat::P2, 20);
        set_life(s, Seat::P3, 60);
    });
    assert_eq!(aims, [("greedy", Seat::P3), ("champion", Seat::P3)]);
}

/// Cruel Edict ("Target opponent sacrifices a creature of their choice.") is aimed at the
/// opponent who threatens most: P2, whose Craw Wurm is the most valuable permanent.
#[test]
fn target_opponent_removal_aims_at_the_leader() {
    let (t, mut s) = pod();
    put(&t, &mut s, Seat::P0, names::SWAMP, Zone::Battlefield);
    put(&t, &mut s, Seat::P0, names::SWAMP, Zone::Battlefield);
    let edict = put(&t, &mut s, Seat::P0, names::CRUEL_EDICT, Zone::Hand);
    put(&t, &mut s, Seat::P1, names::MEMNITE, Zone::Battlefield);
    put(&t, &mut s, Seat::P2, names::CRAW_WURM, Zone::Battlefield);
    put(&t, &mut s, Seat::P3, names::MEMNITE, Zone::Battlefield);
    let values = CardValues::new(&t);
    assert_eq!(
        threat::leader(&values, Observation::new(&s, Seat::P0), Seat::P0),
        Seat::P2
    );
    let mut x = Scratch::<Large>::new();
    let d = decide(&t, &mut s, &mut x);
    let cast = (0..d.len() as u16)
        .map(Choice)
        .find(|&c| matches!(d.candidates.option(c), Some(Opt::Cast { slot, .. }) if slot == edict))
        .expect("Cruel Edict is castable");
    apply(&mut s, &t, &mut x, &mut Replay, cast);
    let mut greedy = GreedyAgent::new(&t);
    for asked in 1.. {
        let d = decide(&t, &mut s, &mut x);
        assert_eq!(d.player, Seat::P0, "{d:?}");
        let c = greedy.choose(observe(&s, &t, &mut x, d.decider), &d, AgentDecision(asked));
        if d.candidates.options().any(|o| matches!(o, Opt::Player(_))) {
            assert_eq!(d.candidates.option(c), Some(Opt::Player(Seat::P2)));
            return;
        }
        apply(&mut s, &t, &mut x, &mut Replay, c);
    }
}

/// P1, at 4 life, blocks only the creature attacking it: the Hill Giant attacking P1 deals 3,
/// which leaves P1 alive, so P1 does not throw its Memnite in front of it, though the Craw
/// Wurm attacking P2 would make the total lethal.
#[test]
fn blocks_only_for_the_creatures_attacking_it() {
    let (t, mut s) = pod();
    let giant = put(&t, &mut s, Seat::P0, names::HILL_GIANT, Zone::Battlefield);
    let wurm = put(&t, &mut s, Seat::P0, names::CRAW_WURM, Zone::Battlefield);
    let memnite = put(&t, &mut s, Seat::P1, names::MEMNITE, Zone::Battlefield);
    set_life(&mut s, Seat::P1, 4);
    let mut x = Scratch::<Large>::new();
    for (creature, player) in [(giant, Seat::P1), (wurm, Seat::P2)] {
        let mut d = decide(&t, &mut s, &mut x);
        while d.kind == DecisionKind::Priority {
            pick(&t, &mut s, &mut x, &d, Opt::Pass);
            d = decide(&t, &mut s, &mut x);
        }
        pick(&t, &mut s, &mut x, &d, Opt::attack(creature));
        let aim = decide(&t, &mut s, &mut x);
        pick(&t, &mut s, &mut x, &aim, Opt::AttackPlayer(player));
    }
    let mut greedy = GreedyAgent::new(&t);
    let d = loop {
        let d = decide(&t, &mut s, &mut x);
        match d.kind {
            DecisionKind::Blocker => break d,
            DecisionKind::Attacker => pick(&t, &mut s, &mut x, &d, Opt::Done),
            _ => {
                let c = greedy.choose(observe(&s, &t, &mut x, d.decider), &d, AgentDecision(0));
                apply(&mut s, &t, &mut x, &mut Replay, c);
            }
        }
    };
    assert_eq!(d.player, Seat::P1);
    assert!(d.candidates.options().any(|o| o == Opt::Block(memnite)));
    let c = greedy.choose(observe(&s, &t, &mut x, d.decider), &d, AgentDecision(0));
    assert_eq!(d.candidates.option(c), Some(Opt::Done));
}

/// Of opponents who threaten as much, the leader is the first in turn order after the asking
/// player.
#[test]
fn threat_ties_go_to_the_first_in_turn_order() {
    let (t, s) = pod();
    let values = CardValues::new(&t);
    let obs = Observation::new(&s, Seat::P0);
    let threats: Vec<f64> = Seat::ALL[..4]
        .iter()
        .map(|&p| threat::threat(&values, obs, Seat::P0, p))
        .collect();
    assert!(
        threats.iter().all(|&v| (v - threats[0]).abs() < 1e-9),
        "{threats:?}"
    );
    for (me, leader) in [
        (Seat::P0, Seat::P1),
        (Seat::P1, Seat::P2),
        (Seat::P2, Seat::P3),
        (Seat::P3, Seat::P0),
    ] {
        let obs = Observation::new(&s, me);
        assert_eq!(threat::leader(&values, obs, me), leader, "{me:?}");
    }
}
