//! The active player who passes their precombat main phase with the stack empty passes their
//! postcombat main phase too, unless a player acts or creatures attack in between. Search
//! plays its lines so (`Profile::passes_quiet_main`), and an agent in a game passes that
//! postcombat main phase without searching, as its search assumed it would.

use crate::common::table_of;
use vellum_engine::{
    DecisionKind, GameTable, Opt, PlayerSet, Profile, Replay, Scratch, Seat, State, Step, TurnStep,
    apply, next, observe,
};
use vellum_search::{Agent, AgentDecision, Budget, GreedyAgent, LongSearch, Mcts, Settings, Sight};

/// Follows a game from the outside: whether the active player passed their precombat main
/// phase with the stack empty and nothing that would make the postcombat main phase differ
/// has been seen since. Whatever the engine counts as an action, the test sees too (a
/// priority answered other than by passing, anything on the stack, an attack), so a main
/// phase the engine calls quiet is quiet here.
#[derive(Default)]
struct Quiet(Option<u16>);

impl Quiet {
    /// Notes the answer `pass` (whether it passed priority) to a decision of `kind` in `s`,
    /// before it is applied.
    fn before(&mut self, s: &State, kind: DecisionKind, pass: bool) {
        let turn = s.turn();
        if self.0.is_some_and(|t| t != turn.number()) || !s.stack().is_empty() {
            self.0 = None;
        }
        if kind == DecisionKind::Priority && !pass {
            self.0 = None;
        } else if kind == DecisionKind::Priority
            && turn.step() == TurnStep::PrecombatMain
            && turn.priority() == turn.active()
            && s.stack().is_empty()
        {
            self.0 = Some(turn.number());
        }
    }

    /// Notes the state once an answer is applied.
    fn after(&mut self, s: &State) {
        if s.turn().attacked() || !s.stack().is_empty() {
            self.0 = None;
        }
    }

    fn quiet(&self, s: &State) -> bool {
        self.0 == Some(s.turn().number())
    }
}

/// Whether `d` is the active player's priority in their postcombat main phase with the stack
/// empty.
fn main_two(s: &State, d: &vellum_engine::Decision) -> bool {
    d.kind == DecisionKind::Priority
        && d.player == s.turn().active()
        && s.turn().step() == TurnStep::PostcombatMain
        && s.stack().is_empty()
}

/// What one postcombat main phase of the agent's showed.
struct MainTwo {
    quiet: bool,
    searched: bool,
    passed: bool,
}

/// Plays the agent in seat 0 against greedy through turn `last_turn`, recording each of the
/// agent's postcombat main phase priorities with more than one candidate.
fn play_turns(table: &GameTable, seed: u64, last_turn: u16, mut agent: impl Agent) -> Vec<MainTwo> {
    let mut s = State::new(table, seed, Profile::SMART).unwrap();
    let mut greedy = GreedyAgent::new(table);
    let mut x = Scratch::new();
    let mut own = AgentDecision(0);
    let mut quiet = Quiet::default();
    let mut log = Vec::new();
    while let Step::Decide(d) = next(&mut s, table, &mut x, &mut Replay) {
        if s.turn().number() > last_turn {
            break;
        }
        let obs = observe(&s, table, &mut x, d.decider);
        let c = if d.player == Seat::P0 {
            agent.choose(obs, &d, own.take())
        } else {
            greedy.choose(obs, &d, AgentDecision(0))
        };
        let pass = d.candidates.option(c) == Some(Opt::Pass);
        if d.player == Seat::P0 && main_two(&s, &d) && d.len() > 1 {
            log.push(MainTwo {
                quiet: quiet.quiet(&s),
                searched: agent.last_search().is_some(),
                passed: pass,
            });
        }
        quiet.before(&s, d.kind, pass);
        apply(&mut s, table, &mut x, &mut Replay, c);
        quiet.after(&s);
    }
    log
}

/// Checks over several games that the agent passes a postcombat main phase unsearched only
/// after a quiet precombat main phase, and that it does so at least once. The postcombat main
/// phases that are not quiet are checked under search's profile below, as these short games
/// may show the agent none with a choice.
fn check(t: &GameTable, mut agent: impl FnMut(u64) -> Box<dyn Agent>) {
    let mut skipped = 0;
    for seed in 0..6 {
        for m2 in play_turns(t, seed, 7, agent(seed)) {
            if !m2.searched {
                skipped += 1;
                assert!(m2.passed, "seed {seed}: an unsearched main phase 2 passes");
                assert!(m2.quiet, "seed {seed}: skipped after an action or attack");
            }
        }
    }
    assert!(skipped > 0, "no main phase 2 was skipped");
}

#[test]
fn mcts_skips_main_two_after_a_quiet_main_one() {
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
fn long_search_skips_main_two_after_a_quiet_main_one() {
    let t = table_of(["legacy-deadguy-ale"; 2]);
    let settings = Settings {
        family: "pimc2/hidden/rollout/tuned".parse().unwrap(),
        work: 2_000,
        threads: 1,
        miniature: None,
    };
    check(&t, |seed| Box::new(LongSearch::new(&t, settings, seed)));
}

/// Counts, over greedy games under `profile`, the active player's postcombat main phase
/// priorities asked after a precombat main phase the engine calls quiet, and all of them.
fn main_twos(t: &GameTable, profile: Profile) -> (usize, usize) {
    let (mut after_quiet, mut all) = (0, 0);
    for seed in 0..6 {
        let mut s = State::new(t, seed, profile).unwrap();
        let mut agents = [GreedyAgent::new(t), GreedyAgent::new(t)];
        let mut x = Scratch::new();
        while let Step::Decide(d) = next(&mut s, t, &mut x, &mut Replay) {
            if s.turn().number() > 7 {
                break;
            }
            if main_two(&s, &d) {
                all += 1;
                after_quiet += usize::from(s.turn().quiet_main());
            }
            let obs = observe(&s, t, &mut x, d.decider);
            let c = agents[d.player.index()].choose(obs, &d, AgentDecision(0));
            apply(&mut s, t, &mut x, &mut Replay, c);
        }
    }
    (after_quiet, all)
}

#[test]
fn search_profile_passes_main_two_after_a_quiet_main_one() {
    let t = table_of(["legacy-deadguy-ale"; 2]);
    let (asked_quiet, _) = main_twos(
        &t,
        Profile {
            passes_quiet_main: PlayerSet::EVERYONE,
            ..Profile::SMART
        },
    );
    assert_eq!(asked_quiet, 0, "a quiet main phase 2 was asked");
    // Without the setting the same games do ask such main phases, so the test above saw some.
    let (asked_quiet, all) = main_twos(&t, Profile::SMART);
    assert!(
        asked_quiet > 0 && all > asked_quiet,
        "{asked_quiet} of {all}"
    );
}
