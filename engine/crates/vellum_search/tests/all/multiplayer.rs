//! Search in a game of more than two players: one value per seat (max-n). A finished game
//! scores 1 for its winner, and a draw an even share for each player still in it; a cutoff's
//! evaluation is a softmax over the players' linear scores, which for two players is the
//! logistic function the weights were fitted for; and the long-think searcher answers a
//! decision of a four- and a six-seat game.

use vellum_cards::{CARDS, names};
use vellum_engine::rng::SplitMix64;
use vellum_engine::{
    Decklist, Format, GameTable, Large, Outcome, PlayerSet, Profile, Replay, Scratch, Seat, State,
    Step, apply, next, observe,
};
use vellum_search::{
    Agent, AgentDecision, FEATURES, Features, GreedyAgent, LongSearch, Settings, WEIGHTS, linear,
    outcome_values, sigmoid, softmax,
};

/// For two players the softmax of their linear scores is the logistic function of the
/// difference between their features, so a game of two scores as it did before games seated
/// more players.
#[test]
fn two_player_softmax_is_the_sigmoid_of_the_difference() {
    let mut rng = SplitMix64::new(7);
    let mut feature = || (rng.next_u64() >> 11) as f64 / (1u64 << 53) as f64 * 60.0 - 20.0;
    let both = PlayerSet::of(Seat::BOTH);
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
    let both = outcome_values(Outcome::Draw, PlayerSet::of(Seat::BOTH));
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
