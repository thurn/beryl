//! Fair deals: a game started from the deal, out of many candidates, that both players are
//! judged equally likely to win.
//!
//! A new game's seed fixes everything about its deal: the library order (each player's library
//! or the shared library), so both opening hands and every later draw, the coin flip for who
//! chooses to play first, and the reshuffle after a mulligan. [`fair_seed`] deals [`Fairness::deals`] candidate seeds and plays each one
//! out [`Fairness::playouts`] times with the rollout policy in both seats, on the full state:
//! both players see every card. It keeps the candidate whose first seat won closest to half of
//! its playouts. Mulligans and the choice to play or draw happen inside the playouts like any
//! other decision, so the judgment counts them.
//!
//! An even game is not enough: a deal where both players mulligan to five can come out even,
//! and an ordinary shuffle gives one seat a mulligan about one game in five. So before judging,
//! [`fair_seed`] plays each candidate's opening with the rollout policy, deterministically, up
//! to the first turn, and judges only the candidates where neither player took a mulligan: both
//! keep their first seven. The seed fixes the reshuffle after a mulligan too, so this is the
//! opening the policy would play every time. A free mulligan (the shared-deck format's
//! redraw) keeps seven cards and does not count. When no candidate passes, all are judged.
//!
//! The rollout policy alone plays the same game every time from one deal, so the playouts use
//! softmax rollouts ([`Softmax`]), which draw each decision from the policy's scores. Each
//! candidate's playouts draw from a random stream seeded from that candidate alone, so the
//! seed kept depends only on the starting seed and the counts, never on how many threads ran.
//!
//! [`Fairness::limit`] caps how long the judging takes, so a slow machine still starts its game
//! within a few seconds. The playouts run in rounds of [`ROUND`] per deal, and judging stops
//! after the first round that ends past the limit, with every deal judged on the same number of
//! playouts. A deal stopped early is judged on fewer playouts, so past the limit the seed kept
//! depends on how fast the machine is. Without a limit, or when the limit is never reached, it
//! does not.

use std::thread;
use std::time::{Duration, Instant};

use vellum_engine::rng::SplitMix64;
use vellum_engine::{CardTable, GameTable, Layout, Outcome, Profile, Scratch, Seat, State};
use vellum_search::{RolloutPolicy, Softmax, rollout_to, soft_rollout};

use crate::game::with_stops_for;
use crate::perturb::Dealt;
use crate::replay::ReplayFile;
use crate::{SessionError, StartGame, perturb};

/// How hard [`fair_seed`] looks for a fair deal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fairness {
    /// Candidate deals judged.
    pub deals: u32,
    /// Playouts per candidate. At 1000, one standard error of a near-even deal's win rate is
    /// about 1.6 points. Fewer let the pick favor deals that only looked even by chance: at
    /// 300, deals picked from 100 rejudged as far as 44% on 1000 fresh playouts.
    pub playouts: u32,
    /// The wall-clock time after which judging stops at the end of the current round, or `None`
    /// to play every playout. Tests set `None`, so their result never depends on the machine's
    /// speed.
    pub limit: Option<Duration>,
}

impl Fairness {
    /// The Mac's: about 6 s on the project's 18-core Mac, where 100 deals of 300 playouts
    /// took 1.9 s in a release build (2026-11-14). The 8 s limit only stops a slower machine.
    pub const DESKTOP: Fairness = Fairness {
        deals: 100,
        playouts: 1000,
        limit: Some(Duration::from_secs(8)),
    };

    /// The phone's: a twenty-fifth of the Mac's work, for its fewer and slower cores.
    pub const PHONE: Fairness = Fairness {
        deals: 20,
        playouts: 200,
        limit: Some(Duration::from_secs(8)),
    };

    /// This build's: [`Fairness::PHONE`] on iOS and Android, else [`Fairness::DESKTOP`].
    pub const THIS_DEVICE: Fairness = if cfg!(any(target_os = "ios", target_os = "android")) {
        Fairness::PHONE
    } else {
        Fairness::DESKTOP
    };
}

/// The softmax temperature of the playouts, in the rollout policy's score points: the
/// search's own (`vellum_search::long`).
const TEMPERATURE: f64 = 10.0;

/// Playouts per deal in one round of judging. [`Fairness::limit`] is checked between rounds.
const ROUND: u32 = 50;

/// The seed, out of `fairness.deals` candidates drawn from `start.seed`, whose deal the first
/// seat wins closest to half the time, among the candidates where both players keep their
/// first seven ([`keeps_seven`]), or among all of them when none does.
pub fn fair_seed(
    cards: &'static CardTable,
    start: &StartGame,
    fairness: Fairness,
) -> Result<u64, SessionError> {
    let began = Instant::now();
    let out_of_time = || fairness.limit.is_some_and(|limit| began.elapsed() >= limit);
    let (table, _) = ReplayFile::dealt(start).setup(cards)?;
    let profile = with_stops_for(Profile::SMART, start.stops, start.human);
    let policy = RolloutPolicy::new(&table);
    let mut stream = SplitMix64::new(start.seed);
    let seeds: Vec<u64> = (0..fairness.deals).map(|_| stream.next_u64()).collect();
    let dealt = seeds
        .iter()
        .map(|&seed| Ok((seed, perturb::new_game(&table, seed, profile)?)))
        .collect::<Result<Vec<_>, SessionError>>()?;
    let (keep, mulligan): (Vec<_>, Vec<_>) = dealt
        .into_iter()
        .partition(|(_, state)| keeps_seven(&table, &policy, state));
    let judged = if keep.is_empty() { mulligan } else { keep };
    let (seeds, states): (Vec<u64>, Vec<Dealt>) = judged.into_iter().unzip();
    let rates = win_rates(
        &table,
        &policy,
        &seeds,
        &states,
        fairness.playouts,
        &out_of_time,
    );
    let best = rates
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (*a - 0.5).abs().total_cmp(&(*b - 0.5).abs()))
        .map_or(0, |(i, _)| i);
    Ok(seeds.get(best).copied().unwrap_or(start.seed))
}

/// Whether every player keeps their first seven cards when the rollout policy plays `state`'s
/// opening, deterministically, up to the first turn: nobody takes a regular mulligan. A free
/// mulligan is not counted in a player's mulligans.
fn keeps_seven(table: &GameTable, policy: &RolloutPolicy, state: &Dealt) -> bool {
    fn keeps<L: Layout>(table: &GameTable, policy: &RolloutPolicy, state: &State<L>) -> bool {
        let mut s = state.clone();
        // Ends at the first decision of the first turn, or earlier if the game ends.
        let _ = rollout_to(&mut s, table, &mut Scratch::new(), policy, 1);
        !s.players().any(|seat| s.player(seat).mulligans() > 0)
    }
    match state {
        Dealt::Small(s) => keeps(table, policy, s),
        Dealt::Large(s) => keeps(table, policy, s),
    }
}

/// One deal's judging so far: its playouts' random stream and the first seat's points.
struct Judge {
    rng: SplitMix64,
    /// Two for each first-seat win, one for each draw or stalled playout.
    points: u32,
}

impl Judge {
    fn new(seed: u64) -> Judge {
        // A stream apart from the deal's own: the deal's seed also drives its shuffles.
        Judge {
            rng: SplitMix64::new(SplitMix64::new(seed).next_u64()),
            points: 0,
        }
    }

    /// Plays `playouts` more softmax rollouts of `state`'s deal.
    fn play<L: Layout>(
        &mut self,
        table: &GameTable,
        policy: &RolloutPolicy,
        state: &State<L>,
        playouts: u32,
    ) {
        let mut x = Scratch::new();
        for _ in 0..playouts {
            let mut s = state.clone();
            let mut soft = Softmax {
                rng: &mut self.rng,
                temperature: TEMPERATURE,
            };
            self.points += match soft_rollout(&mut s, table, &mut x, policy, &mut soft) {
                Outcome::Win(Seat::P0) => 2,
                Outcome::Win(_) => 0,
                Outcome::Draw | Outcome::Stalled(_) => 1,
            };
        }
    }
}

/// Each deal's first-seat win rate over up to `playouts` softmax rollouts, played in rounds of
/// [`ROUND`] and stopped after the first round that ends with `out_of_time` true. Every deal
/// plays the same number of playouts. A draw, or a playout the engine gave up on, counts as half.
fn win_rates(
    table: &GameTable,
    policy: &RolloutPolicy,
    seeds: &[u64],
    states: &[Dealt],
    playouts: u32,
    out_of_time: &dyn Fn() -> bool,
) -> Vec<f64> {
    let mut judges: Vec<Judge> = seeds.iter().map(|&seed| Judge::new(seed)).collect();
    let mut played = 0u32;
    while played < playouts {
        let round = ROUND.min(playouts - played);
        play_round(table, policy, states, &mut judges, round);
        played += round;
        if out_of_time() {
            break;
        }
    }
    judges
        .iter()
        .map(|judge| f64::from(judge.points) / f64::from(2 * played.max(1)))
        .collect()
}

/// Plays `playouts` more rollouts of every deal, the deals split among the machine's cores.
fn play_round(
    table: &GameTable,
    policy: &RolloutPolicy,
    states: &[Dealt],
    judges: &mut [Judge],
    playouts: u32,
) {
    let threads = thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let chunk = states.len().div_ceil(threads).max(1);
    thread::scope(|scope| {
        for (judges, states) in judges.chunks_mut(chunk).zip(states.chunks(chunk)) {
            scope.spawn(move || {
                for (judge, state) in judges.iter_mut().zip(states) {
                    match state {
                        Dealt::Small(s) => judge.play(table, policy, s, playouts),
                        Dealt::Large(s) => judge.play(table, policy, s, playouts),
                    }
                }
            });
        }
    });
}
