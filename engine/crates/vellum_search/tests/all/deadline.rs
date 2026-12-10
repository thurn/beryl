//! A long-think search under a time limit ([`LongSearch::with_deadline`]), as the AI seats of
//! an interactive game of more than two players search. Each test counts time on a clock that
//! moves on a fixed amount at every reading, so what a search does before its deadline depends
//! on how often it reads the clock, never on the machine's speed.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use vellum_cards::{CARDS, names};
use vellum_engine::{
    Bitboard, Candidates, Choice, Decision, Decklist, Format, GameTable, Large, Layout, OPTIONS,
    Profile, Replay, Scratch, State, Step, apply, next, observe,
};
use vellum_search::stop::{Clock, Timing};
use vellum_search::{
    APP_OPPONENT, Agent, AgentDecision, DEADLINE_WORK, GreedyAgent, LongSearch, Settings,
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
            let mut one = <Large as Layout>::Queue::<_, OPTIONS>::default();
            one.push(d.candidates.option(Choice(0)).unwrap());
            Candidates::Options(one)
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
