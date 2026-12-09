//! The calibration search measures a real decision's search and changes nothing.

use vellum_cards::CARDS;
use vellum_cards::decks::WU_CONTROL;
use vellum_engine::{Format, GameTable, Profile, State};
use vellum_search::calibrate::{first_searched, measure, timed};

/// The WU Control mirror's opening, played on to its first searched decision.
fn position() -> (GameTable, State) {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [WU_CONTROL, WU_CONTROL]).unwrap();
    let s = State::new(&t, 0x00C0_FFEE, Profile::SMART).unwrap();
    let s = first_searched(&t, &s, 1).expect("a searched decision before the game ends");
    (t, s)
}

#[test]
fn the_calibration_search_spends_its_budget_at_a_positive_rate() {
    let (t, s) = position();
    let steps = 50_000;
    let (spent, _) = timed(&t, &s, steps, 7);
    assert!(spent > 0, "the measured decision was searched");
    // The search checks its budget between rounds, so it may overrun by one round's work.
    assert!(spent <= 2 * steps, "spent {spent} of {steps}");
    let rate = measure(&t, &s, steps, 7);
    assert!(rate.is_finite() && rate > 0.0, "{rate}");
}

#[test]
fn measuring_leaves_the_position_as_it_was() {
    let (t, s) = position();
    let before = s.canonical_hash();
    let _ = measure(&t, &s, 20_000, 7);
    assert_eq!(s.canonical_hash(), before);
}
