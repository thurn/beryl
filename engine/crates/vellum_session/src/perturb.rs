//! Perturbations of what a save must not depend on (architecture §14), for tests: the seed's
//! derivation, the order a decision lists its candidates in, and the slot numbers cards get.
//! A save replays the same under each, so it depends on what the rules of Magic define, not
//! on engine internals. The frozen corpus is held to that (`tests/corpus.rs`).
//!
//! A perturbation holds on one thread, while [`with`] runs. It reaches only replay and the
//! setup of a game: nothing in search.

use std::cell::Cell;
use vellum_messages::Msg;

use vellum_engine::rng::SplitMix64;
use vellum_engine::state::Pending;
use vellum_engine::{Choice, GameTable, Large, Layout, Profile, Seat, Small, State, StepPosition};

use crate::SessionError;

/// What a replay on this thread perturbs. The default perturbs nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Perturbation {
    /// Derives the game's random streams from its seed another way: every shuffle, the deal
    /// into slots and each coin flip fall otherwise.
    pub seed: bool,
    /// The order each decision lists its candidates in, as replay matches answers.
    pub order: Order,
    /// Deals each deck into its slots last first ([`vellum_engine::State::reverse_deck_slots`]).
    pub slots: bool,
}

/// An order a decision's candidates are listed in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    /// As the engine lists them.
    #[default]
    Listed,
    /// Last first.
    Reversed,
    /// Shuffled, by a fixed seed.
    Shuffled,
}

impl Perturbation {
    /// Each perturbation on its own: its name, the first save format that replays the same
    /// under it, and the perturbation. Older formats leave ties to the candidate's index: a
    /// version 2 save replays from its seed, and one before version 6 names too little of an
    /// object to tell apart every two that differ (a token copy and its card, a summoning
    /// sick creature and one that is not).
    pub const EACH: [(&str, u8, Perturbation); 4] = [
        (
            "another seed derivation",
            3,
            Perturbation {
                seed: true,
                order: Order::Listed,
                slots: false,
            },
        ),
        (
            "candidates reversed",
            6,
            Perturbation {
                seed: false,
                order: Order::Reversed,
                slots: false,
            },
        ),
        (
            "candidates shuffled",
            6,
            Perturbation {
                seed: false,
                order: Order::Shuffled,
                slots: false,
            },
        ),
        (
            "other slot numbers",
            6,
            Perturbation {
                seed: false,
                order: Order::Listed,
                slots: true,
            },
        ),
    ];
}

thread_local! {
    // Cross-target Clippy reports this const initializer as non-const through `thread_local!`.
    #[allow(clippy::missing_const_for_thread_local)]
    static CURRENT: Cell<Perturbation> = const {
        Cell::new(Perturbation { seed: false, order: Order::Listed, slots: false })
    };
}

/// Runs `f` with `p` perturbing this thread's replays and game setups.
pub fn with<T>(p: Perturbation, f: impl FnOnce() -> T) -> T {
    /// Puts back the perturbation before, though `f` panics.
    struct Restore(Perturbation);
    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.set(self.0);
        }
    }
    let _restore = Restore(CURRENT.replace(p));
    f()
}

/// This thread's perturbation.
pub(crate) fn current() -> Perturbation {
    CURRENT.get()
}

/// The seed the game's random streams start from, for a game recorded with `seed`.
pub(crate) fn seed(seed: u64) -> u64 {
    if current().seed {
        SplitMix64::new(seed ^ 0x0dd5_eed5).next_u64()
    } else {
        seed
    }
}

/// A new game's state before its first decision, in the layout it was dealt in.
pub enum Dealt {
    /// The decks fit [`Small`], the layout search runs on: every game that does starts here.
    Small(Box<State<Small>>),
    /// A deck has more cards, or the table more distinct cards, than [`Small`] holds, so the
    /// game is dealt in [`Large`] and stays there.
    Large(Box<State<Large>>),
}

/// A layout a state can be handed to a session in: the layout [`Dealt`] holds it in.
pub trait Deal: Layout + Sized {
    /// `state` as a [`Dealt`] game.
    fn dealt(state: Box<State<Self>>) -> Dealt;
}

impl Deal for Small {
    fn dealt(state: Box<State<Small>>) -> Dealt {
        Dealt::Small(state)
    }
}

impl Deal for Large {
    fn dealt(state: Box<State<Large>>) -> Dealt {
        Dealt::Large(state)
    }
}

impl Dealt {
    /// The state, if the game was dealt in [`Small`].
    pub fn small(self) -> Option<State<Small>> {
        match self {
            Dealt::Small(s) => Some(*s),
            Dealt::Large(_) => None,
        }
    }

    /// The seat that chooses whether to play or draw, if that is the open decision, and where
    /// the game stands.
    pub(crate) fn opening(&self) -> (Option<Seat>, StepPosition) {
        fn chooser<L: Layout>(s: &State<L>) -> Option<Seat> {
            match s.pending() {
                Pending::PlayOrDraw { chooser } => Some(*chooser),
                _ => None,
            }
        }
        match self {
            Dealt::Small(s) => (chooser(s), s.step_position()),
            Dealt::Large(s) => (chooser(s), s.step_position()),
        }
    }
}

/// A new game between the decks of `t`, recorded with `seed` ([`State::deal`]): in [`Small`]
/// when it fits, else in [`Large`]. Only a game that fits neither is refused.
pub(crate) fn new_game(t: &GameTable, seed: u64, profile: Profile) -> Result<Dealt, SessionError> {
    let seed = self::seed(seed);
    let refused = |misfit: vellum_engine::Misfit| SessionError::Deck {
        reason: Msg::error_cause(misfit.to_string()),
    };
    let mut dealt = match State::<Small>::deal(t, seed, profile) {
        Ok(state) => Dealt::Small(Box::new(state)),
        Err(_) => Dealt::Large(Box::new(
            State::<Large>::deal(t, seed, profile).map_err(refused)?,
        )),
    };
    if current().slots {
        match &mut dealt {
            Dealt::Small(s) => s.board().reverse_deck_slots(),
            Dealt::Large(s) => s.board().reverse_deck_slots(),
        }
    }
    Ok(dealt)
}

/// The candidates of a decision of `n`, in the order this thread lists them.
pub(crate) fn candidates(n: u16) -> Vec<Choice> {
    let mut listed: Vec<Choice> = (0..n).map(Choice).collect();
    match current().order {
        Order::Listed => {}
        Order::Reversed => listed.reverse(),
        Order::Shuffled => SplitMix64::new(0x5a1f_f1ed).shuffle(&mut listed),
    }
    listed
}
