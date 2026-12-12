//! The rollout policy for Shark Typhoon's "Cycling {X}{1}{U}" and "When you cycle this card,
//! create an X/X blue Shark creature token with flying": a rollout cycles it only with mana to
//! spare for an X of 1 or more, and answers X with the most it can pay.

use vellum_cards::{CARDS, names};
use vellum_engine::{
    Choice, Decision, DecisionKind, Format, GameTable, Opt, Profile, Replay, Scratch, Seat, State,
    Step, TurnStep, Zone, apply, next, observe,
};
use vellum_search::RolloutPolicy;

/// A game in the starting player's main phase with Shark Typhoon in hand and `islands`
/// untapped Islands, and its open decision.
fn position(islands: usize) -> (GameTable, State, Scratch, Decision) {
    let deck = &[(1, names::SHARK_TYPHOON), (20, names::ISLAND)][..];
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [deck, deck]).unwrap();
    let mut s: State = State::new(&t, 0, Profile::SMART).unwrap();
    s.board().begin_at(3, Seat::P0, TurnStep::PrecombatMain);
    let mut placed = 0;
    for slot in s.library(Seat::P0).to_vec() {
        let name = s.definition_name(&t, slot);
        if name == names::SHARK_TYPHOON {
            s.board().place(slot, Zone::Hand).unwrap();
        } else if name == names::ISLAND && placed < islands {
            placed += 1;
            s.board().place(slot, Zone::Battlefield).unwrap();
        }
    }
    let mut x = Scratch::new();
    let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
        panic!("the game ended");
    };
    (t, s, x, d)
}

/// The index of the first option of `d` that `want` accepts.
fn option(d: &Decision, want: impl Fn(Opt) -> bool) -> usize {
    (0..d.len())
        .find(|&i| d.candidates.option(Choice(i as u16)).is_some_and(&want))
        .expect("the option is offered")
}

fn cycling(opt: Opt) -> bool {
    matches!(opt, Opt::Activate { .. })
}

#[test]
fn x_cycling_with_a_sized_effect_waits_for_an_x_of_one_or_more() {
    for (islands, worth_it) in [(2, false), (3, true), (5, true)] {
        let (t, s, mut x, d) = position(islands);
        let policy = RolloutPolicy::new(&t);
        let obs = observe(&s, &t, &mut x, d.decider);
        let scores = policy.scores(&t, obs, &d);
        let score = scores[option(&d, cycling)].expect("cycling is scored");
        assert_eq!(score > 0, worth_it, "{islands} Islands: {score}");
    }
}

#[test]
fn x_cycling_picks_the_largest_affordable_x() {
    let (t, mut s, mut x, d) = position(5);
    let activate = option(&d, cycling);
    apply(&mut s, &t, &mut x, &mut Replay, Choice(activate as u16));
    let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
        panic!("the game ended");
    };
    assert_eq!(d.kind, DecisionKind::X);
    let policy = RolloutPolicy::new(&t);
    let obs = observe(&s, &t, &mut x, d.decider);
    let scores = policy.scores(&t, obs, &d);
    let best = (0..d.len()).max_by_key(|&i| scores[i]).unwrap();
    assert_eq!(
        d.candidates.option(Choice(best as u16)),
        Some(Opt::Number(3)),
        "five Islands pay {{1}}{{U}} and X = 3"
    );
}
