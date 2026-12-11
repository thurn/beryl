//! A tournament of Commander pods of 2 to `Seat::MAX` seats. Every game seats all the agents at
//! one table, rotating the order game by game so that no agent keeps a seat: agent `i` sits in
//! seat `(i + g) mod N` in game `g`. A win scores 1 for its agent, and a draw splits 1 among
//! the players still in the game at its end.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use serde::Serialize;
use vellum_card_names::decks::COMMANDER_DECKS;
use vellum_engine::Outcome;
use vellum_search::Budget;

use super::game_seed;
use crate::Catalog;
use crate::game::{self, Played, play};

/// One agent's results over a pod tournament's games.
#[derive(Debug, Default, Serialize)]
pub struct Entrant {
    pub agent: String,
    pub wins: u32,
    /// Wins, and each draw's share of a point among the players still in the game.
    pub score: f64,
}

/// A pod tournament's results.
#[derive(Debug, Serialize)]
pub struct Results {
    pub seed: u64,
    pub seats: usize,
    pub games: u32,
    pub draws: u32,
    pub stalls: u32,
    /// The mean turn the games ended on.
    pub mean_turns: f64,
    /// Each agent, in the order they were named.
    pub entrants: Vec<Entrant>,
}

/// The entrant who sat in `seat` in game `game` of a pod of `seats`: agent `i` sits in seat
/// `(i + game) mod seats`.
fn entrant_in(seat: usize, game: u32, seats: usize) -> usize {
    (seat + seats - game as usize % seats) % seats
}

/// Plays `games` games of one pod, one agent a seat, each game's seats rotated by one. `decks`
/// are the Commander decks of the seats, one each, or with none the test-bed decks
/// ([`COMMANDER_DECKS`]) in order, repeated for a pod of more than four. The deck belongs to
/// the seat, not to the agent, so over a rotation each agent plays every deck.
pub fn run(
    catalog: &'static Catalog,
    agents: &[String],
    decks: Option<&[String]>,
    games: u32,
    seed: u64,
    budget: Budget,
    check: bool,
) -> Result<Results, String> {
    let seats = agents.len();
    let keys: Vec<String> = match decks {
        Some(decks) => decks.to_vec(),
        None => (0..seats)
            .map(|i| COMMANDER_DECKS[i % COMMANDER_DECKS.len()].to_owned())
            .collect(),
    };
    if keys.len() != seats {
        return Err(format!(
            "the pod has {seats} seats and {} decks were named",
            keys.len()
        ));
    }
    let t = game::commander_table(catalog, &keys)?;
    // Games run in parallel, one thread each, so a search grows its trees one after another.
    let budget = Budget {
        parallel: false,
        ..budget
    };
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<(u32, Played)>> = Mutex::new(Vec::new());
    let failure: Mutex<Option<String>> = Mutex::new(None);
    let workers = thread::available_parallelism().map_or(1, usize::from);
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let g = next.fetch_add(1, Ordering::Relaxed);
                    let Ok(g) = u32::try_from(g) else { break };
                    if g >= games {
                        break;
                    }
                    let names: Vec<&str> = (0..seats)
                        .map(|seat| agents[entrant_in(seat, g, seats)].as_str())
                        .collect();
                    match play(&t, game_seed(seed, 0, g), &names, budget, check, None) {
                        Ok(played) => results.lock().unwrap().push((g, played)),
                        Err(e) => {
                            failure.lock().unwrap().get_or_insert(e);
                            next.store(games as usize, Ordering::Relaxed);
                        }
                    }
                }
            });
        }
    });
    if let Some(e) = failure.into_inner().unwrap() {
        return Err(e);
    }
    let mut out = Results {
        seed,
        seats,
        games: 0,
        draws: 0,
        stalls: 0,
        mean_turns: 0.0,
        entrants: agents
            .iter()
            .map(|agent| Entrant {
                agent: agent.clone(),
                ..Entrant::default()
            })
            .collect(),
    };
    let mut turns = 0u64;
    for (g, played) in results.into_inner().unwrap() {
        out.games += 1;
        turns += u64::from(played.turns);
        match played.outcome {
            Outcome::Win(seat) => {
                let winner = &mut out.entrants[entrant_in(seat.index(), g, seats)];
                winner.wins += 1;
                winner.score += 1.0;
            }
            Outcome::Draw => {
                out.draws += 1;
                let share = 1.0 / f64::from(played.survivors.count().max(1));
                for seat in played.survivors.in_seat_order() {
                    out.entrants[entrant_in(seat.index(), g, seats)].score += share;
                }
            }
            Outcome::Stalled(_) => out.stalls += 1,
        }
    }
    out.mean_turns = turns as f64 / f64::from(out.games.max(1));
    Ok(out)
}

/// The results as a table.
pub fn table(r: &Results) -> String {
    use std::fmt::Write as _;
    let mut out = format!(
        "{} seats, {} games, {} draws, {} stalls, mean turn {:.1}\n{:<32} {:>6} {:>7}\n",
        r.seats, r.games, r.draws, r.stalls, r.mean_turns, "agent", "wins", "score"
    );
    for (i, e) in r.entrants.iter().enumerate() {
        let _ = writeln!(
            out,
            "{:<32} {:>6} {:>7.2}",
            format!("{i} {}", e.agent),
            e.wins,
            e.score
        );
    }
    out
}
