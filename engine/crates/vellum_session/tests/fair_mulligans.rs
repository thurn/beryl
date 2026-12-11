//! Whether Fair deal favours deals with deep mulligans: a measurement, not a regression test.

use vellum_card_names::decks;
use vellum_cards::CARDS;
use vellum_engine::rng::SplitMix64;
use vellum_engine::{Layout, Scratch, Seat, State};
use vellum_search::{RolloutPolicy, rollout_to};
use vellum_session::StartGame;
use vellum_session::fair::{Fairness, fair_seed};
use vellum_session::perturb::Dealt;
use vellum_session::replay::ReplayFile;

/// The Fair deal each start is judged with: the phone's, as in the measurement below.
const FAIRNESS: Fairness = Fairness {
    deals: 20,
    playouts: 200,
    limit: None,
};

/// Seeds measured when `FAIR_MULLIGAN_SEEDS` is unset.
const DEFAULT_SEEDS: u64 = 500;

/// Mulligans each seat takes before the first turn, as the rollout policy's keep decision
/// plays them out. A mulligan to 5 or fewer cards is the second mulligan or a later one.
fn mulligans(start: &StartGame, seed: u64) -> [u8; 2] {
    let mut start = start.clone();
    start.seed = seed;
    let (table, dealt) = ReplayFile::dealt(&start).setup(&CARDS).unwrap();
    let policy = RolloutPolicy::new(&table);
    fn count<L: Layout>(
        s: &mut State<L>,
        table: &vellum_engine::GameTable,
        policy: &RolloutPolicy,
    ) -> [u8; 2] {
        let mut x = Scratch::new();
        // Stopped at the first decision of turn 1, so every opening decision has been made.
        let _ = rollout_to(s, table, &mut x, policy, 1);
        [Seat::new(0), Seat::new(1)].map(|seat| s.player(seat).mulligans())
    }
    match dealt {
        Dealt::Small(mut s) => count(&mut s, &table, &policy),
        Dealt::Large(mut s) => count(&mut s, &table, &policy),
    }
}

/// Counts of hands per seat: those that mulliganed, those that mulliganed to 5 or fewer, and
/// all of them.
#[derive(Default)]
struct Tally {
    any: [u32; 2],
    deep: [u32; 2],
    hands: u32,
}

impl Tally {
    fn add(&mut self, taken: [u8; 2]) {
        self.hands += 1;
        for seat in 0..2 {
            self.any[seat] += u32::from(taken[seat] >= 1);
            self.deep[seat] += u32::from(taken[seat] >= 2);
        }
    }

    fn print(&self, label: &str, seats: [&str; 2]) {
        let percent = |n: u32| 100.0 * f64::from(n) / f64::from(self.hands.max(1));
        for seat in 0..2 {
            println!(
                "{label:>8} {:<14} mulligan {:5.1}%   to 5 or fewer {:5.1}%   ({} hands)",
                seats[seat],
                percent(self.any[seat]),
                percent(self.deep[seat]),
                self.hands
            );
        }
    }
}

fn measure(title: &str, seats: [&str; 2], mut start: StartGame, seeds: u64) {
    let (mut raw, mut pool, mut fair) = (Tally::default(), Tally::default(), Tally::default());
    for k in 0..seeds {
        start.seed = 0x1234_5678 + k * 7919;
        // The candidates `fair_seed` judges: the first deals of the start seed's stream.
        let mut stream = SplitMix64::new(start.seed);
        for _ in 0..FAIRNESS.deals {
            pool.add(mulligans(&start, stream.next_u64()));
        }
        raw.add(mulligans(&start, start.seed));
        let picked = fair_seed(&CARDS, &start, FAIRNESS).unwrap();
        fair.add(mulligans(&start, picked));
    }
    println!("{title}: {seeds} start seeds");
    raw.print("raw", seats);
    pool.print("pool", seats);
    fair.print("fair", seats);
}

/// Measures whether Fair deal picks deals in which a seat mulligans more often than an ordinary
/// shuffle does. For each start seed it prints, per seat, the mulligan rate and the rate of
/// mulligans to 5 or fewer cards for the raw seed, for the whole pool of 20 candidate deals
/// and for the deal Fair deal picks. Mulligans are counted by the rollout policy's keep
/// decision, up to the first turn.
///
/// Run the full measurement with
/// `FAIR_MULLIGAN_SEEDS=500 ignite test --ignored fair_mulligans` (500 is the default; the
/// whole run takes several minutes of machine time, so use a small count such as 10 to check
/// the test itself). The start seeds are `0x12345678 + k * 7919`, the fairness is 20 deals
/// of 200 playouts with no time limit, and the decks are Eldrazi Aggro against WU Control
/// (Eldrazi in seat 0), then the Eldrazi mirror.
///
/// The baseline is the measurement made for the report that asked whether Fair deal makes deep
/// mulligans likely (500 start seeds, ticket EFGVQ.12's close reason lists the rates). It found
/// no bias: the fair pick's rates matched the raw seeds' and the pool's within sampling noise.
#[test]
#[ignore = "a measurement: takes minutes at the default 500 start seeds"]
fn fair_deal_does_not_favour_deep_mulligans() {
    let seeds = std::env::var("FAIR_MULLIGAN_SEEDS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(DEFAULT_SEEDS);
    let mirror = vellum_session::start_game("legacy-eldrazi-aggro", "greedy", 0).unwrap();
    let mut versus = mirror.clone();
    versus.decks[1] = decks::owned(decks::WU_CONTROL);
    measure(
        "Eldrazi against WU Control",
        ["Eldrazi", "WU Control"],
        versus,
        seeds,
    );
    measure(
        "Eldrazi mirror",
        ["Eldrazi seat 0", "Eldrazi seat 1"],
        mirror,
        seeds,
    );
}
