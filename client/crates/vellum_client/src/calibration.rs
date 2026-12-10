//! The fixed position the app measures the machine's search speed on, to pick the effort
//! slider's starting level ([`vellum_search::calibrate`]).
//!
//! `vellum_search` cannot name the cards, so the client, which links them, deals the position.

use vellum_cards::CARDS;
use vellum_cards::decks::WU_CONTROL;
use vellum_engine::{GameTable, State};
use vellum_search::calibrate::{self, CALIBRATION_STEPS, Calibration, Slider, first_searched};
use vellum_session::{Format, ReplayFile, Seat, StartGame, StopsSetting};

/// The seed the position is dealt from: the one the rollout benchmark's corpus games are
/// played from (`vellum_bench::rollout::SEED`).
const SEED: u64 = 0x00C0_FFEE;

/// The opening of a game of the WU Control mirror dealt from [`SEED`] as a new game in the app
/// is dealt, played on by the app's opponent in both seats to the first decision it really
/// searches. The returned state is just before that decision.
#[must_use]
pub fn calibration_position() -> (GameTable, State) {
    let deck = || -> Vec<(u8, String)> {
        WU_CONTROL
            .iter()
            .map(|&(n, name)| (n, name.to_owned()))
            .collect()
    };
    let start = StartGame {
        seed: SEED,
        format: Format::CONSTRUCTED,
        decks: [deck(), deck()],
        human: Seat::P0,
        opponent: vellum_search::CHAMPION.to_owned(),
        stops: StopsSetting::default(),
        sideboards: [Vec::new(), Vec::new()],
    };
    let (table, state) = ReplayFile::dealt(&start)
        .setup(&CARDS)
        .expect("the WU Control mirror deals");
    let state = state.small().expect("the WU Control mirror fits Small");
    let state = first_searched(&table, &state, SEED).expect("the opening reaches a search");
    (table, state)
}

/// Measures the fixed opening with the start screen slider's range and step.
pub(crate) fn measure() -> Calibration {
    let step = kit_ui::widgets::STEP;
    calibrate::run(
        &calibration_position(),
        CALIBRATION_STEPS,
        SEED,
        Slider {
            step,
            least: step,
            most: 100,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use vellum_engine::{Replay, Scratch, Step, next};

    /// The measured position is the same on every deal, or calibrations on two runs would
    /// measure different searches. It is the choice to play or draw: the mulligans come after it.
    /// The test compares two deals and does not pin a hash, because the hash changes whenever
    /// the kernel's state layout does (a new counter, more seats), which says nothing about
    /// whether the position is stable.
    #[test]
    fn the_calibration_position_is_stable() {
        let decision = || {
            let (table, state) = calibration_position();
            let mut s = state;
            let Step::Decide(d) = next(&mut s, &table, &mut Scratch::new(), &mut Replay) else {
                panic!("the position comes to a decision");
            };
            (d.len(), state.canonical_hash())
        };
        let first = decision();
        assert_eq!(first.0, 2, "the position is the choice to play or draw");
        assert_eq!(first, decision(), "two deals reached different positions");
    }
}
