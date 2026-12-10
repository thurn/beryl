//! An agent that passed its precombat main phase and sees nothing change passes its
//! postcombat main phase without searching again, and searches as before after any change.

use crate::common::table_of;
use vellum_engine::{
    DecisionKind, GameTable, Opt, Profile, Replay, Scratch, Seat, State, Step, TurnStep, apply,
    next, observe,
};
use vellum_search::{Agent, AgentDecision, Budget, GreedyAgent, LongSearch, Mcts, Settings, Sight};

/// What one priority decision of the agent's showed and how it was answered.
#[allow(
    clippy::struct_excessive_bools,
    reason = "a flat record of one decision for assertions"
)]
struct Seen {
    turn: u16,
    step: TurnStep,
    passed: bool,
    searched: bool,
    /// Whether the agent had more than one candidate.
    choice: bool,
    /// Whether the agent had done anything but pass since its last pass in precombat main.
    acted: bool,
}

/// Plays the agent in seat 0 against greedy through turn `turns`, recording the agent's
/// priority decisions in its own main phases with an empty stack.
fn play_turns(table: &GameTable, seed: u64, last_turn: u16, mut agent: impl Agent) -> Vec<Seen> {
    let mut s = State::new(table, seed, Profile::SMART).unwrap();
    let mut greedy = GreedyAgent::new(table);
    let mut x = Scratch::new();
    let mut own = AgentDecision(0);
    let mut log = Vec::new();
    let (mut turn, mut acted) = (0, false);
    while let Step::Decide(d) = next(&mut s, table, &mut x, &mut Replay) {
        if s.turn().number() > last_turn {
            break;
        }
        let obs = observe(&s, table, &mut x, d.decider);
        let c = if d.player == Seat::P0 {
            let c = agent.choose(obs, &d, own.take());
            let step = s.turn().step();
            if s.turn().number() != turn {
                (turn, acted) = (s.turn().number(), false);
            }
            let pass = d.candidates.option(c) == Some(Opt::Pass);
            if d.kind == DecisionKind::Priority
                && s.turn().active() == Seat::P0
                && s.stack().is_empty()
                && matches!(step, TurnStep::PrecombatMain | TurnStep::PostcombatMain)
            {
                log.push(Seen {
                    turn,
                    step,
                    passed: pass,
                    searched: agent.last_search().is_some(),
                    choice: d.len() > 1,
                    acted,
                });
            }
            // A pass in precombat main is the position main phase 2 is compared with.
            acted = if pass && step == TurnStep::PrecombatMain {
                false
            } else {
                acted || !pass
            };
            c
        } else {
            greedy.choose(obs, &d, AgentDecision(0))
        };
        apply(&mut s, table, &mut x, &mut Replay, c);
    }
    log
}

/// Checks the skip over several games: it happens, it only passes, and it never happens
/// after the agent did something.
fn check(t: &GameTable, mut agent: impl FnMut(u64) -> Box<dyn Agent>) {
    let mut skipped = 0;
    for seed in 0..6 {
        let log = play_turns(t, seed, 7, agent(seed));
        for (i, m2) in log.iter().enumerate() {
            if m2.step != TurnStep::PostcombatMain || !m2.choice {
                continue;
            }
            let m1 = log[..i]
                .iter()
                .rfind(|m| m.turn == m2.turn && m.step == TurnStep::PrecombatMain);
            let after_pass = m1.is_some_and(|m| m.passed && m.choice);
            if !m2.searched {
                skipped += 1;
                assert!(m2.passed && after_pass, "seed {seed} turn {}", m2.turn);
                // Whatever the agent did earlier in the turn changed the position.
                assert!(
                    !m2.acted,
                    "seed {seed} turn {} skipped after acting",
                    m2.turn
                );
            }
        }
    }
    assert!(skipped > 0, "no main phase 2 was skipped");
}

#[test]
fn mcts_skips_main_two_after_an_unchanged_pass() {
    let t = table_of(["legacy-deadguy-ale"; 2]);
    let budget = Budget {
        iterations: 4,
        trees: 2,
        parallel: false,
    };
    check(&t, |seed| {
        Box::new(Mcts::new(&t, Sight::Hidden, budget, seed))
    });
}

#[test]
fn long_search_skips_main_two_after_an_unchanged_pass() {
    let t = table_of(["legacy-deadguy-ale"; 2]);
    let settings = Settings {
        family: "pimc2/hidden/rollout/tuned".parse().unwrap(),
        work: 2_000,
        threads: 1,
        miniature: None,
    };
    check(&t, |seed| Box::new(LongSearch::new(&t, settings, seed)));
}
