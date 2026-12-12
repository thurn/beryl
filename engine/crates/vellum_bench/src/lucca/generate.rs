//! Playing the champion's games the corpus is cut from, for the `lucca-corpus` binary.
//!
//! Each pairing plays one game of seed [`seed`], the champion (`APP_OPPONENT` at
//! [`WORK`] engine steps a decision, on one thread, wrapped in `Widening` as the app's
//! `deep_family` wraps it) in both seats. As each turn of deck `i`'s seat begins, from
//! [`FIRST_TURN`] on, the board is cut ([`Checkpoint::of`]); a cut whose checkpoint is clean
//! and whose turn [`reach`]es a decision of a kind still missing becomes that kind's position.
//! A game that ends without both kinds is followed by the next seed's (`^ 1`, `^ 2`, ...), up
//! to [`TRIES`] games, after which the pairing fails.

use vellum_engine::rng::SplitMix64;
use vellum_engine::{
    Choice, GameTable, Large, Layout, Outcome, Profile, Replay, Scratch, Seat, Small, StallReason,
    State, Step, StepPosition, apply, next_in_step, observe,
};
use vellum_search::{APP_OPPONENT, Agent, AgentDecision, LongSearch, Settings, Widening};
use vellum_session::checkpoint::{Checkpoint, clean};

use super::{
    DANDAN, DANDAN_GAMES, DECKS, FIRST_TURN, FIXTURE, File, Kind, PAIRINGS, Position, dandan_table,
    find, first_deck_seat, table,
};

/// The champion's engine steps a decision in the games.
pub const WORK: u64 = 1_000_000;

/// Games a pairing may play to find a position of each kind.
pub const TRIES: u64 = 8;

/// The last turn a game is played to: past it, the game gives no position.
const LAST_TURN: u16 = 30;

/// The first game seed of pairing `p`, or of Dandân game `p`; try `k` plays `seed(p) ^ k`.
pub fn seed(p: u64) -> u64 {
    0x00C0_FFEE ^ (p << 8)
}

/// The seeds of a game's two agents, each seat's from its own stream, as `vellum_cli` seeds
/// its games' agents.
fn seat_seeds(seed: u64) -> [u64; 2] {
    let mut rng = SplitMix64::new(seed ^ 0xa9e1_7c3b_55d0_e4f1);
    [rng.next_u64(), rng.next_u64()]
}

/// A job of the generator: one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    Pairing(usize),
    Dandan,
}

impl Job {
    /// Every file, the pairings in [`PAIRINGS`] order and then Dandân.
    pub fn all() -> Vec<Job> {
        (0..PAIRINGS.len())
            .map(Job::Pairing)
            .chain([Job::Dandan])
            .collect()
    }

    pub fn pairing(self) -> Option<usize> {
        match self {
            Job::Pairing(p) => Some(p),
            Job::Dandan => None,
        }
    }

    /// Games this job plays, one or more seeds each.
    fn games(self) -> u64 {
        match self {
            Job::Pairing(_) => 1,
            Job::Dandan => DANDAN_GAMES,
        }
    }
}

/// Plays a job's games and builds its file.
///
/// # Errors
///
/// When a game yields no position of a kind within [`TRIES`] seeds, naming the job, or a
/// board does not fit its table.
pub fn file(job: Job) -> Result<File, String> {
    let (t, decks) = match job {
        Job::Pairing(p) => {
            let (i, j) = PAIRINGS[p];
            (table(p), vec![DECKS[i].to_owned(), DECKS[j].to_owned()])
        }
        Job::Dandan => (dandan_table(), vec![DANDAN.to_owned()]),
    };
    let mut positions = Vec::new();
    for g in 0..job.games() {
        let (base, seat) = match job {
            Job::Pairing(p) => (seed(p as u64), first_deck_seat(p)),
            Job::Dandan => (seed(g), if g % 2 == 0 { Seat::P0 } else { Seat::P1 }),
        };
        let mut found: [Option<Position>; 2] = [None, None];
        for k in 0..TRIES {
            cut(&t, base ^ k, seat, &mut found)
                .map_err(|e| format!("{}, game {:#x}: {e}", decks.join(" vs "), base ^ k))?;
            if found.iter().all(Option::is_some) {
                break;
            }
        }
        for (kind, position) in Kind::BOTH.into_iter().zip(found) {
            positions.push(position.ok_or_else(|| {
                format!(
                    "{}: no {kind:?} position in {TRIES} games from seed {base:#x}",
                    decks.join(" vs ")
                )
            })?);
        }
    }
    Ok(File {
        fixture: FIXTURE.to_owned(),
        decks,
        positions,
    })
}

/// The engine call a game makes next.
#[derive(Clone, Copy)]
enum Call {
    /// Advance within the step at the position.
    Next(StepPosition),
    /// Apply a choice made within the step at the position.
    Apply(Choice, StepPosition),
}

/// How a layout's part of a game ended.
enum Left<L: Layout> {
    /// The game is over, or past what it is played for.
    Done,
    /// A call ran out of a capacity: the state before it, and the call to make again.
    Full(Box<State<L>>, Call),
}

/// Plays game `seed` on `t`, filling the kinds still missing in `found` with cuts at the
/// turns `seat` begins.
fn cut(
    t: &GameTable,
    seed: u64,
    seat: Seat,
    found: &mut [Option<Position>; 2],
) -> Result<(), String> {
    let settings = Settings {
        family: APP_OPPONENT,
        work: WORK,
        threads: 1,
        miniature: None,
    };
    let mut agents =
        seat_seeds(seed).map(|s| Widening::new(LongSearch::<Small>::new(t, settings, s)));
    let mut asked = [AgentDecision(0); 2];
    // Named as it starts, since the generator's profile aborts on a panic without saying
    // which game it was in.
    eprintln!("game {seed:#x} starts");
    let mut cutter = Cutter {
        t,
        seed,
        seat,
        found,
    };
    // A table whose decks outgrow `Small` (a deck of more than 100 cards) is played in `Large` from
    // the start, as the app's session starts it.
    let Ok(s) = State::<Small>::deal(t, seed, Profile::SMART) else {
        let s = State::<Large>::deal(t, seed, Profile::SMART).map_err(|e| e.to_string())?;
        let at = s.step_position();
        return match play(t, s, Call::Next(at), &mut agents, &mut asked, &mut cutter)? {
            Left::Done => Ok(()),
            Left::Full(..) => Err(format!("game {seed:#x} ran out of room in Large")),
        };
    };
    let at = s.step_position();
    match play(t, s, Call::Next(at), &mut agents, &mut asked, &mut cutter)? {
        Left::Done => Ok(()),
        Left::Full(before, call) => {
            match play(
                t,
                before.widen(),
                call,
                &mut agents,
                &mut asked,
                &mut cutter,
            )? {
                Left::Done => Ok(()),
                Left::Full(..) => Err(format!("game {seed:#x} ran out of room in Large")),
            }
        }
    }
}

/// What a game cuts its positions with.
struct Cutter<'a> {
    t: &'a GameTable,
    seed: u64,
    seat: Seat,
    found: &'a mut [Option<Position>; 2],
}

impl Cutter<'_> {
    /// Cuts `s` as its turn begins. Whether every kind is found.
    fn turn_begins<L: Layout>(&mut self, s: &State<L>) -> Result<bool, String> {
        let turn = s.turn();
        if turn.number() >= FIRST_TURN && turn.active() == self.seat {
            let board = Checkpoint::of(self.t, s);
            if clean(&board) {
                for (kind, slot) in Kind::BOTH.into_iter().zip(self.found.iter_mut()) {
                    if slot.is_some() {
                        continue;
                    }
                    let position = Position {
                        seed: self.seed,
                        turn: turn.number(),
                        kind,
                        board: board.clone(),
                    };
                    if find(self.t, &position)?.is_some() {
                        *slot = Some(position);
                    }
                }
            }
        }
        Ok(self.found.iter().all(Option::is_some))
    }
}

/// Plays `s` in its layout from `call` until the game ends, every kind is found, the game
/// passes [`LAST_TURN`], or a call runs out of a capacity.
#[allow(clippy::large_types_passed_by_value)] // The state the game is played on.
fn play<L: Layout, A: Agent<L>>(
    t: &GameTable,
    mut s: State<L>,
    mut call: Call,
    agents: &mut [A; 2],
    asked: &mut [AgentDecision; 2],
    cutter: &mut Cutter<'_>,
) -> Result<Left<L>, String> {
    let mut x = Scratch::<L>::new();
    loop {
        let before = s.clone();
        let step = match call {
            Call::Next(at) => next_in_step(&mut s, t, &mut x, &mut Replay, at),
            Call::Apply(c, _) => {
                apply(&mut s, t, &mut x, &mut Replay, c);
                None
            }
        };
        if s.outcome() == Some(Outcome::Stalled(StallReason::Capacity)) {
            return Ok(Left::Full(Box::new(before), call));
        }
        call = match (call, step) {
            (Call::Next(at), None) => {
                let turn = s.turn().number();
                // A turn is seen as its upkeep begins, as a save's checkpoint is taken.
                if turn != at.turn && cutter.turn_begins(&s)? || turn > LAST_TURN {
                    return Ok(Left::Done);
                }
                Call::Next(s.step_position())
            }
            (_, Some(Step::Over(_))) => return Ok(Left::Done),
            (Call::Next(at), Some(Step::Decide(d))) => {
                let i = d.decider.index();
                let c = agents[i].choose(observe(&s, t, &mut x, d.decider), &d, asked[i].take());
                Call::Apply(c, at)
            }
            (Call::Apply(_, at), _) => Call::Next(at),
        };
    }
}
