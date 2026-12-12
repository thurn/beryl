//! A long-think search under a time limit ([`LongSearch::with_deadline`]), as the AI seats of
//! an interactive game of more than two players search. Each test counts time on a clock that
//! moves on a fixed amount at every reading, so what a search does before its deadline depends
//! on how often it reads the clock, never on the machine's speed.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use vellum_cards::{CARDS, names};
use vellum_engine::{
    Bitboard, Candidates, Choice, Decision, Decklist, Format, GameTable, Large, Observation,
    Profile, Replay, Scratch, State, Step, apply, next, observe,
};
use vellum_scenario::Live;
use vellum_scenario::prelude::*;
use vellum_search::stop::{Clock, Timing};
use vellum_search::{
    APP_OPPONENT, AdaptiveReport, Agent, AgentDecision, DEADLINE_WORK, DecisionClass, GreedyAgent,
    LongSearch, Settings,
};

/// A clock that moves on `step` at every reading, and counts its readings.
struct Ticks {
    reads: AtomicU64,
    step: Duration,
}

impl Ticks {
    fn new(step: Duration) -> Arc<Ticks> {
        Arc::new(Ticks {
            reads: AtomicU64::new(0),
            step,
        })
    }

    fn reads(&self) -> u64 {
        self.reads.load(Ordering::Relaxed)
    }
}

impl Clock for Ticks {
    fn now(&self) -> Duration {
        let n = self.reads.fetch_add(1, Ordering::Relaxed);
        self.step * u32::try_from(n).unwrap_or(u32::MAX)
    }
}

/// Free creatures and lands, as the four-seat search tests play: no mana ability is ever
/// activated.
const FREE: &Decklist = &[
    (20, names::FOREST),
    (20, names::MEMNITE),
    (20, names::ORNITHOPTER),
];

/// A four-seat game under `profile` played by the greedy agent until `wanted` holds of a decision.
fn four_seats(
    profile: Profile,
    wanted: impl Fn(&State<Large>, &Decision<Large>) -> bool,
) -> (GameTable, State<Large>, Decision<Large>) {
    let decks: Vec<&Decklist> = vec![FREE; 4];
    let sideboards: Vec<&Decklist> = vec![&[]; 4];
    let t = GameTable::for_seats(Format::CONSTRUCTED, &CARDS, &decks, &sideboards).unwrap();
    let mut s = State::<Large>::deal(&t, 11, profile).unwrap();
    let mut x = Scratch::<Large>::new();
    let mut greedy = GreedyAgent::new(&t);
    loop {
        match next(&mut s, &t, &mut x, &mut Replay) {
            Step::Over(outcome) => panic!("the game ended: {outcome:?}"),
            Step::Decide(d) if wanted(&s, &d) => return (t, s, d),
            Step::Decide(d) => {
                let c = greedy.choose(observe(&s, &t, &mut x, d.decider), &d, AgentDecision(0));
                apply(&mut s, &t, &mut x, &mut Replay, c);
            }
        }
    }
}

/// A decision on the third turn or later with more than two candidates.
fn open_decision(s: &State<Large>, d: &Decision<Large>) -> bool {
    d.len() > 2 && s.turn().number() >= 3
}

/// A search of `family` with ample steps on one thread, under `limit` on `clock`.
fn timed(t: &GameTable, family: &str, clock: &Arc<Ticks>, limit: Duration) -> LongSearch<Large> {
    let family = if family == "champion" {
        APP_OPPONENT
    } else {
        family.parse().unwrap()
    };
    let settings = Settings {
        family,
        work: DEADLINE_WORK,
        threads: 1,
        miniature: None,
    };
    let clock: Arc<dyn Clock> = clock.clone();
    LongSearch::<Large>::new(t, settings, 3).with_deadline(Timing { limit, clock })
}

/// With ample steps, the deadline ends the search, and it answers a four-seat decision with
/// a legal choice after searching it: a tree search, a sampling one and the champion's turn
/// search.
#[test]
fn a_deadline_search_answers_a_four_seat_decision() {
    let (t, s, d) = four_seats(Profile::SMART, open_decision);
    for family in [
        "pimc2/hidden/cut1/tuned",
        "ismcts2/hidden/rollout/tuned",
        "champion",
    ] {
        let clock = Ticks::new(Duration::from_micros(100));
        let mut agent = timed(&t, family, &clock, Duration::from_millis(200));
        let mut x = Scratch::<Large>::new();
        let c = agent.choose(observe(&s, &t, &mut x, d.decider), &d, AgentDecision(0));
        assert!(usize::from(c.index()) < d.len(), "{family}: {c:?}");
        let search = agent.last_search().expect("a search");
        assert!(search.rollouts > 0, "{family}: {search:?}");
        assert!(
            search.work < DEADLINE_WORK,
            "{family}: the steps ran out first"
        );
        assert!(
            clock.reads() >= 2_000,
            "{family}: ended before its deadline"
        );
    }
}

/// A deadline of zero leaves no iteration for any candidate, so the search plays the rollout
/// policy's choice.
#[test]
fn a_deadline_of_zero_plays_the_rollout_policy() {
    let (t, s, d) = four_seats(Profile::SMART, open_decision);
    for family in [
        "pimc2/hidden/cut1/tuned",
        "ismcts2/hidden/rollout/tuned",
        "champion",
    ] {
        let clock = Ticks::new(Duration::from_millis(1));
        let mut agent = timed(&t, family, &clock, Duration::ZERO);
        let mut x = Scratch::<Large>::new();
        let obs = observe(&s, &t, &mut x, d.decider);
        let c = agent.choose(obs, &d, AgentDecision(0));
        let policy = if family == "champion" {
            APP_OPPONENT
        } else {
            family.parse().unwrap()
        }
        .root_policy(&t);
        assert_eq!(c, policy.choose(&t, obs, &d), "{family}");
    }
}

/// A decision with one candidate, the first of a real one alone, is answered at once: the
/// clock is read once, as the deadline starts, and never by a search.
#[test]
fn a_deadline_search_answers_a_single_candidate_at_once() {
    let (t, s, mut d) = four_seats(Profile::SMART, open_decision);
    d.candidates = match &d.candidates {
        Candidates::Objects(_) => {
            Candidates::Objects(Bitboard::single(d.candidates.object(Choice(0)).unwrap()))
        }
        Candidates::Options(_) => {
            Candidates::Options(vec![d.candidates.option(Choice(0)).unwrap()])
        }
        other => panic!("{other:?}"),
    };
    assert_eq!(d.len(), 1);
    let clock = Ticks::new(Duration::from_millis(1));
    let mut agent = timed(&t, "champion", &clock, Duration::from_secs(1));
    let mut x = Scratch::<Large>::new();
    let c = agent.choose(observe(&s, &t, &mut x, d.decider), &d, AgentDecision(0));
    assert_eq!(c, Choice(0));
    assert!(agent.last_search().is_none());
    assert_eq!(clock.reads(), 1);
}

/// The slider's work the adaptive tests give their agent: a tenth of the app's, so that a test
/// build searches each decision in about a second.
const ADAPTIVE_W: u64 = 3_000_000;

/// The adaptive opponent at [`ADAPTIVE_W`] on one thread, its time limits counted on `clock`
/// when it has one, and in steps alone when not.
fn adaptive(t: &GameTable, clock: Option<&Arc<Ticks>>) -> LongSearch {
    let settings = Settings {
        family: APP_OPPONENT,
        work: ADAPTIVE_W,
        threads: 1,
        miniature: None,
    };
    let clock = clock.cloned().map(|clock| -> Arc<dyn Clock> { clock });
    LongSearch::new(t, settings, 5).adaptive(clock)
}

/// The decision `next` reaches in `scenario` after `setup`, which is the first seat's.
fn adaptive_position(scenario: &Scenario, setup: &[Action], next: Action) -> (Live, Decision) {
    let mut live = Live::new(&CARDS, scenario).unwrap();
    for &action in setup {
        live.act(action).unwrap();
    }
    let Ok(Step::Decide(d)) = live.position(next) else {
        panic!("{}: no decision", scenario.name);
    };
    assert_eq!(d.player, P0, "{}", scenario.name);
    (live, d)
}

/// The opponent's main phase on turn 3: the first seat holds a fetchland and a Force of
/// Negation it can pitch a Brainstorm to.
fn their_turn(title: &'static str) -> Scenario {
    Scenario::setup()
        .at(3, P1, TurnStep::PrecombatMain)
        .library(P0, &[names::ISLAND; 20])
        .library(P1, &[names::ISLAND; 20])
        .titled(title)
        .battlefield(P0, &[names::POLLUTED_DELTA, names::TROPICAL_ISLAND])
        .hand(P0, &[names::FORCE_OF_NEGATION, names::BRAINSTORM])
        .battlefield(
            P1,
            &[
                names::FOREST,
                names::FOREST,
                names::ISLAND,
                names::TROPICAL_ISLAND,
            ],
        )
        .hand(
            P1,
            &[names::PONDER, names::ALUREN, names::ACERERAK_THE_ARCHLICH],
        )
}

/// Asks `agent` decision `d` of `live` as its decision `at`, and returns the choice and the
/// adaptive report of its search.
fn ask(
    agent: &mut LongSearch,
    live: &Live,
    d: &Decision,
    at: u32,
) -> (Choice, Option<AdaptiveReport>, u64) {
    let c = agent.choose(
        Observation::new(live.state(), d.decider),
        d,
        AgentDecision(at),
    );
    let search = agent.last_search();
    (
        c,
        search.and_then(|s| s.adaptive),
        search.map_or(0, |s| s.work),
    )
}

/// A routine response, with the fetchland's activation a legal alternative to passing, is a
/// response: a pilot of at most `W / 50` that may escalate to `W / 10`, its time limit 850 ms
/// at most, counted from when it was asked, and the search spends no more than its allowance.
/// On a clock that moves 1 ms each reading it ends within that limit and a few readings.
#[test]
fn an_adaptive_routine_response_is_short() {
    let scenario = their_turn("The opponent's Ponder, with a fetchland to crack");
    let (live, d) = adaptive_position(&scenario, &[THEM.casts(names::PONDER)], ME.passes());
    assert!(d.len() >= 2, "passing and the fetchland at least");
    let clock = Ticks::new(Duration::from_millis(1));
    let mut agent = adaptive(live.table(), Some(&clock));
    let (c, report, work) = ask(&mut agent, &live, &d, 0);
    assert!(usize::from(c.index()) < d.len());
    let report = report.expect("an adaptive search reports its allowance");
    assert_eq!(report.class, DecisionClass::Response);
    assert!(report.allocated <= ADAPTIVE_W / 10, "{report:?}");
    assert!(report.deadline_ms.is_some_and(|ms| ms <= 850), "{report:?}");
    assert!(
        work <= report.allocated + ADAPTIVE_W / 100,
        "{work} for {report:?}"
    );
    assert!(
        clock.reads() <= 1_000,
        "{} readings of 1 ms for an 850 ms limit",
        clock.reads()
    );
}

/// The opponent's Aluren with Acererak in hand, a fetchland to crack and Force of Negation in
/// hand: the escalated response still finds the counterspell, and a game played with step
/// limits only answers alike with the same report, so that a seed reproduces the move.
#[test]
fn an_adaptive_response_where_interaction_matters_is_deterministic() {
    let scenario = their_turn("The opponent's Aluren: Force of Negation it");
    let (live, d) = adaptive_position(&scenario, &[THEM.casts(names::ALUREN)], ME.passes());
    let answers: Vec<_> = (0..2)
        .map(|_| ask(&mut adaptive(live.table(), None), &live, &d, 0))
        .collect();
    assert_eq!(answers[0], answers[1], "step limits reproduce the move");
    let (c, report, _) = answers[0];
    let report = report.expect("a search");
    assert_eq!(
        (report.class, report.deadline_ms),
        (DecisionClass::Response, None)
    );
    assert_eq!(
        live.name_of(&d, c),
        Some(names::FORCE_OF_NEGATION),
        "{report:?}"
    );
}

/// Its own turn: an upkeep priority is searched as a response, so the first main phase still
/// gets the full plan of `W` with no time limit; a later plan in the same main phase gets
/// `W / 5` and 1.5 s; and the next turn starts with a full plan again.
#[test]
fn an_adaptive_turn_plans_its_first_main_phase_deeply() {
    let own = |turn: u16, step: TurnStep| {
        Scenario::setup()
            .at(turn, P0, step)
            .library(P0, &[names::ISLAND; 20])
            .library(P1, &[names::ISLAND; 20])
            .titled("Its own turn with Brainstorm and a land to play")
            .battlefield(P0, &[names::TROPICAL_ISLAND, names::POLLUTED_DELTA])
            .hand(P0, &[names::BRAINSTORM, names::PONDER, names::FOREST])
    };
    let clock = Ticks::new(Duration::from_micros(1));
    let (live, d) = adaptive_position(&own(3, TurnStep::Upkeep), &[], ME.passes());
    let mut agent = adaptive(live.table(), Some(&clock));
    let (_, upkeep, _) = ask(&mut agent, &live, &d, 0);
    assert_eq!(
        upkeep.map(|r| r.class),
        Some(DecisionClass::Response),
        "the upkeep is no plan"
    );
    let (live, d) = adaptive_position(&own(3, TurnStep::PrecombatMain), &[], ME.passes());
    let (_, plan, _) = ask(&mut agent, &live, &d, 1);
    let plan = plan.expect("the plan searches");
    assert_eq!(
        (plan.class, plan.allocated),
        (DecisionClass::Plan, ADAPTIVE_W)
    );
    assert_eq!(plan.deadline_ms, None);
    let (_, again, work) = ask(&mut agent, &live, &d, 2);
    let again = again.expect("a later plan searches");
    assert_eq!(again.class, DecisionClass::Replan);
    assert!(again.allocated <= ADAPTIVE_W / 5 && work <= again.allocated);
    assert_eq!(again.deadline_ms, Some(1_500));
    let (live, d) = adaptive_position(&own(5, TurnStep::PrecombatMain), &[], ME.passes());
    let (_, next, _) = ask(&mut agent, &live, &d, 3);
    assert_eq!(next.map(|r| r.class), Some(DecisionClass::Plan));
}

/// A stop request ends the adaptive search as it ends any other, with a legal answer.
#[test]
fn an_adaptive_search_stops_when_asked() {
    let scenario = their_turn("The opponent's Aluren, the game closing");
    let (live, d) = adaptive_position(&scenario, &[THEM.casts(names::ALUREN)], ME.passes());
    let flag = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let mut agent = adaptive(live.table(), None);
    let (c, report, work) =
        vellum_search::stop::while_stoppable(Some(flag), || ask(&mut agent, &live, &d, 0));
    assert!(usize::from(c.index()) < d.len());
    assert!(work < ADAPTIVE_W / 10, "{work} for {report:?}");
}

/// The original opponent is untouched: its searches carry no adaptive report, and the same
/// seed makes the same move with the same work.
#[test]
fn the_original_opponent_keeps_its_fixed_work() {
    let scenario = their_turn("The opponent's Ponder, searched by the original opponent");
    let (live, d) = adaptive_position(&scenario, &[THEM.casts(names::PONDER)], ME.passes());
    let settings = Settings {
        family: APP_OPPONENT,
        work: ADAPTIVE_W / 10,
        threads: 1,
        miniature: None,
    };
    let answers: Vec<_> = (0..2)
        .map(|_| {
            ask(
                &mut LongSearch::new(live.table(), settings, 5),
                &live,
                &d,
                0,
            )
        })
        .collect();
    assert_eq!(answers[0], answers[1]);
    assert_eq!(answers[0].1, None, "no adaptive report");
}
