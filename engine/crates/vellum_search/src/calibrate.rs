//! Calibrating the AI's default effort to the machine it runs on.
//!
//! The start screen's effort slider sets a level, and each level is [`STEPS_PER_LEVEL`]
//! engine steps a decision. A fixed level takes a few seconds on a fast desktop and many times
//! that on a four-core laptop, so the app measures how many engine steps a second a real
//! decision's search runs here ([`measure`]) and starts the slider at the level whose decision
//! takes [`TARGET_SECONDS`] at that rate ([`level_for`]).
//!
//! Measuring only reads: it runs a fresh search on a copy of the position, so it changes
//! nothing any game's search returns.

use std::time::Instant;

use vellum_engine::{GameTable, Replay, Scratch, Small, State, Step, next, observe};

use crate::{APP_OPPONENT, Agent, AgentDecision, LongSearch, Settings, decision_threads, pace};

/// The seconds the calibrated default level's decision should take.
pub const TARGET_SECONDS: f64 = 4.0;

/// The engine steps a decision for each level of the start screen's effort slider.
pub const STEPS_PER_LEVEL: u64 = 400_000;

/// The engine steps the calibration search spends: about a quarter of a second on every core
/// of an 18-thread Mac, and a few seconds on a weak machine.
pub const CALIBRATION_STEPS: u64 = 1_000_000;

/// The engine steps a decision of [`first_searched`]'s play spends: only whether a decision is
/// searched matters there, and that does not depend on the budget.
const PROBE_STEPS: u64 = 10_000;

/// The levels the effort slider offers, which the caller's slider defines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slider {
    /// The difference between neighbouring levels.
    pub step: u8,
    pub least: u8,
    pub most: u8,
}

/// What calibration found: the rate a real decision's search ran at, and the level it gives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Calibration {
    pub steps_per_second: f64,
    pub level: u8,
}

/// The slider level whose decision takes [`TARGET_SECONDS`] at `steps_per_second`, rounded
/// down to a multiple of `step` and clamped to `least..=most`.
#[must_use]
pub fn level_for(steps_per_second: f64, step: u8, least: u8, most: u8) -> u8 {
    let exact = (TARGET_SECONDS * steps_per_second / STEPS_PER_LEVEL as f64).floor();
    // A NaN or negative rate measured nothing: the least level.
    let exact = if exact.is_nan() {
        0.0
    } else {
        exact.clamp(0.0, f64::from(u8::MAX))
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0..=255 above"
    )]
    let level = exact as u8;
    let level = level - level % step.max(1);
    level.clamp(least, most)
}

/// The engine steps a second that one search of [`APP_OPPONENT`]'s family runs at, at `steps`
/// engine steps, on the decision `state` comes to next, with the threads a real decision uses.
/// Zero if `state` comes to no decision, or to one the search answers without searching.
#[must_use]
pub fn measure(table: &GameTable, state: &State, steps: u64, seed: u64) -> f64 {
    let (spent, seconds) = timed(table, state, steps, seed);
    if seconds > 0.0 {
        spent as f64 / seconds
    } else {
        0.0
    }
}

/// The engine steps one calibration search spent, and the seconds it took.
pub fn timed(table: &GameTable, state: &State, steps: u64, seed: u64) -> (u64, f64) {
    // While the stage animates, most of a search's threads wait, and the rate would be the
    // throttle's rather than the machine's.
    debug_assert!(
        !pace::animating(),
        "calibration runs while the stage is still"
    );
    let mut s = *state;
    let mut x = Scratch::new();
    let Step::Decide(d) = next(&mut s, table, &mut x, &mut Replay) else {
        return (0, 0.0);
    };
    let settings = Settings {
        family: APP_OPPONENT,
        work: steps,
        threads: decision_threads(),
        miniature: None,
    };
    let mut agent = LongSearch::<Small>::new(table, settings, seed);
    let started = Instant::now();
    agent.choose(observe(&s, table, &mut x, d.decider), &d, AgentDecision(0));
    let seconds = started.elapsed().as_secs_f64();
    let spent = agent.last_search().map_or(0, |search| search.work);
    (spent, seconds)
}

/// The engine steps a second at `steps` on `position`, and the level of `slider` they give.
#[must_use]
pub fn run(position: &(GameTable, State), steps: u64, seed: u64, slider: Slider) -> Calibration {
    let (table, state) = position;
    let steps_per_second = measure(table, state, steps, seed);
    Calibration {
        steps_per_second,
        level: level_for(steps_per_second, slider.step, slider.least, slider.most),
    }
}

/// The game from `state` played on by [`APP_OPPONENT`] in both seats, seeded with `seed`, up to
/// the first decision it really searches: the state just before that decision. An opening
/// mulligan has one sensible answer and searches nothing, and a rate measured there would be
/// zero. None if the game ends first.
#[must_use]
pub fn first_searched(table: &GameTable, state: &State, seed: u64) -> Option<State> {
    let settings = Settings {
        family: APP_OPPONENT,
        work: PROBE_STEPS,
        threads: 1,
        miniature: None,
    };
    let mut agents = [
        Box::new(LongSearch::<Small>::new(table, settings, seed)),
        Box::new(LongSearch::<Small>::new(table, settings, !seed)),
    ];
    let mut asked = [AgentDecision(0); 2];
    let mut s = *state;
    let mut x = Scratch::new();
    loop {
        let before = s;
        let Step::Decide(d) = next(&mut s, table, &mut x, &mut Replay) else {
            return None;
        };
        let i = d.decider.index();
        let c = agents[i].choose(observe(&s, table, &mut x, d.decider), &d, asked[i].take());
        if agents[i].last_search().is_some() {
            return Some(before);
        }
        vellum_engine::apply(&mut s, table, &mut x, &mut Replay, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLIDER: Slider = Slider {
        step: 5,
        least: 5,
        most: 100,
    };

    fn level(rate: f64) -> u8 {
        level_for(rate, SLIDER.step, SLIDER.least, SLIDER.most)
    }

    /// 7.5M steps a second runs level 75's 30M steps in 4 seconds.
    const AT_75: f64 = 7_500_000.0;

    #[test]
    fn a_rate_that_takes_four_seconds_at_75_gives_75() {
        assert_eq!(level(AT_75), 75);
        assert_eq!(level(AT_75 / 5.0), 15);
    }

    #[test]
    fn tiny_and_enormous_rates_clamp_to_the_slider() {
        assert_eq!(level(0.0), 5);
        assert_eq!(level(1.0), 5);
        assert_eq!(level(f64::NAN), 5);
        assert_eq!(level(1e12), 100);
        assert_eq!(level(f64::INFINITY), 100);
    }

    #[test]
    fn a_rate_between_two_steps_rounds_down() {
        // 4 × 6.9M / 400k = 69: below 70, so 65.
        assert_eq!(level(6_900_000.0), 65);
        assert_eq!(level(6_999_999.0), 65);
        assert_eq!(level(7_000_000.0), 70);
    }
}
