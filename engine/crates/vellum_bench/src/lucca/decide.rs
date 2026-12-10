//! The champion benchmark's subject: the champion (`APP_OPPONENT`) making each reached
//! decision of the corpus, as the app builds it, at a small budget and with few worlds
//! ([`Miniature`]), so that a decision spends its steps in the same phases as a real one at a
//! fraction of the work.
//!
//! Only [`vellum_search::Agent::choose`] is the subject. Loading the corpus, reaching the
//! decision, building the agent and describing its answer happen outside it, and a caller that
//! counts instructions turns counting on and off around `choose` with the `around` callback.

use vellum_engine::rng::SplitMix64;
use vellum_engine::{GameTable, Layout, Scratch, Seat, observe};
use vellum_search::{
    APP_OPPONENT, Agent, AgentDecision, GameAgent, Miniature, Phases, deep_family_on,
};
use vellum_session::save::Chosen;

use super::{Position, Reach, Reached, Set, corpus_dir, load_one, reach};

/// The engine steps the champion spends on each benchmarked decision.
///
/// [`WORK`] and [`MINIATURE`] were chosen by measuring, with `lucca_steps`, the share of the 72
/// pairing decisions' steps that each phase of the search took, against the same decisions
/// searched as the app does (`DEEP_WORK`, every core, no miniature). The reference spent
/// 72.8% in rollouts, 16.6% walking trees and playing lines, 10.2% in the paired check, and
/// under 1% dealing worlds, evaluating and starting iterations. The tries were work 1,000 to
/// 4,000, PIMC world counts 1, 2 and 4 and scoring world counts 2, 4 and 8, kept only when
/// the `decide` group counts 1.2G to 1.8G instructions (about 27k to 31k a step). Every count
/// at work 2,000 or more is over 1.8G, and work 1,000 with 1 world counted 1.14G, under the
/// floor, so work 1,000 with 2 worlds is the only one kept. Its shares are 88.2% rollouts,
/// 3.1% trees, 2.3% paired and 6.1% dealing, a largest gap of 15.4 percentage points (in
/// rollouts). No combination comes within 5 points. A miniature PIMC search grows shallow
/// trees, so its tree share stays low, and with 1 world the gap was 11.9.
///
/// The scoring world count changed nothing at any of these budgets: the turn search finishes
/// none of its proposal lines below about 300k steps, so a benchmarked turn decision deals
/// its worlds (64% of its steps) and stops without scoring any, about 100 steps each.
pub const WORK: u64 = 1_000;

/// The world counts of a benchmarked decision: the trees a PIMC decision plants and the most
/// worlds the turn search scores ([`WORK`] gives how they were chosen).
pub const MINIATURE: Miniature = Miniature {
    pimc_worlds: 2,
    scoring_worlds: 4,
};

/// The threads the reference search, at the app's own budget, runs on: every core, as the app
/// runs it.
pub fn reference_threads() -> u32 {
    std::thread::available_parallelism().map_or(1, |n| u32::try_from(n.get()).unwrap_or(u32::MAX))
}

/// The seed of the champion deciding for `seat` at `position`, each seat's from its own
/// stream of the position's seed.
fn agent_seed(position: &Position, seat: Seat) -> u64 {
    let mut rng = SplitMix64::new(position.seed ^ 0x5eed_c4a3_9105_0b17);
    let first = rng.next_u64();
    if seat.index() == 0 {
        first
    } else {
        rng.next_u64()
    }
}

/// The champion as the app builds it, to decide for `seat` at `position`: `APP_OPPONENT` at
/// `work` steps a decision on `threads` threads, as a `miniature` search or a full one.
pub fn champion(
    t: &GameTable,
    position: &Position,
    seat: Seat,
    work: u64,
    threads: u32,
    miniature: Option<Miniature>,
) -> Box<dyn GameAgent + Send> {
    deep_family_on(
        t,
        agent_seed(position, seat),
        APP_OPPONENT,
        work,
        threads,
        miniature,
    )
}

/// What one decision's search chose and spent.
#[derive(Clone, Debug, PartialEq)]
pub struct Measured {
    pub chosen: Chosen,
    /// The search's engine steps ([`vellum_search::Search::work`]).
    pub work: u64,
    pub phases: Phases,
}

/// `agent` answers the reached decision, `around` called just before and just after
/// `choose`.
pub fn decide(
    t: &GameTable,
    agent: &mut (dyn GameAgent + Send),
    reached: &Reach,
    around: &mut impl FnMut(),
) -> Measured {
    match reached {
        Reach::Small(r) => decide_in(t, agent, r, around),
        Reach::Large(r) => decide_in(t, agent, r, around),
    }
}

fn decide_in<L: Layout, A: Agent<L> + ?Sized>(
    t: &GameTable,
    agent: &mut A,
    r: &Reached<L>,
    around: &mut impl FnMut(),
) -> Measured {
    let mut x = Scratch::<L>::unchecked();
    let obs = observe(&r.state, t, &mut x, r.seat);
    around();
    let c = agent.choose(obs, &r.decision, AgentDecision(0));
    around();
    // A decision the champion answers without searching, such as one its plan for the turn
    // already settled, reports no search and spent nothing.
    let search = agent.last_search();
    Measured {
        chosen: Chosen::new(t, &r.state, &r.decision, c),
        work: search.map_or(0, |s| s.work),
        phases: search.and_then(|s| s.phases).unwrap_or_default(),
    }
}

/// One corpus file's decisions, reached and ready to be decided.
pub struct Workload {
    pub set: Set,
    pub reached: Vec<Reach>,
}

impl Workload {
    /// Pairing `p`'s decisions, or Dandân's for none, from the committed corpus.
    ///
    /// # Panics
    ///
    /// When the file does not load or a position reaches no decision, which the corpus tests
    /// rule out.
    pub fn new(p: Option<usize>) -> Workload {
        let set = load_one(&corpus_dir(), p).unwrap_or_else(|e| panic!("{e}"));
        let reached = set
            .file
            .positions
            .iter()
            .map(|position| reach(&set.table, position).unwrap_or_else(|e| panic!("{e}")))
            .collect();
        Workload { set, reached }
    }

    /// Every file's decisions: the 36 pairings in [`super::PAIRINGS`] order, then Dandân.
    pub fn all() -> Vec<Workload> {
        (0..super::PAIRINGS.len())
            .map(Some)
            .chain([None])
            .map(Workload::new)
            .collect()
    }

    /// A fresh champion for each decision, at `work` steps on `threads` threads.
    pub fn agents(
        &self,
        work: u64,
        threads: u32,
        miniature: Option<Miniature>,
    ) -> Vec<Box<dyn GameAgent + Send>> {
        self.set
            .file
            .positions
            .iter()
            .zip(&self.reached)
            .map(|(position, r)| {
                champion(
                    &self.set.table,
                    position,
                    r.seat(),
                    work,
                    threads,
                    miniature,
                )
            })
            .collect()
    }
}

/// Each of `w`'s decisions decided by a fresh champion, built before `around` is first called,
/// at `work` steps on `threads` threads.
pub fn measure_set(
    w: &Workload,
    work: u64,
    threads: u32,
    miniature: Option<Miniature>,
    around: &mut impl FnMut(),
) -> Vec<Measured> {
    let mut agents = w.agents(work, threads, miniature);
    agents
        .iter_mut()
        .zip(&w.reached)
        .map(|(agent, r)| decide(&w.set.table, agent.as_mut(), r, around))
        .collect()
}
