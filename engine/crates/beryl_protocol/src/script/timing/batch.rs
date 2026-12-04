//! How a batch of like moves in one beat spreads its starts: a deal of many draws, or many
//! cards leaving a graveyard, exile or a library for exile at once.

/// The longest a batch of like moves in one beat staggers, first start to last, in
/// milliseconds.
pub(super) const BATCH_STAGGER: f64 = 1500.0;

/// `stagger`, the time between the starts of two like moves, shortened so that `count` of
/// them stagger no longer than `BATCH_STAGGER` in all.
pub(super) fn batched(stagger: f64, count: usize) -> f64 {
    if count > 1 && stagger > 0.0 {
        #[allow(clippy::cast_precision_loss)]
        let capped = BATCH_STAGGER / count as f64;
        stagger.min(capped)
    } else {
        stagger
    }
}

/// `stagger`, shortened so that the starts of `count` milled cards, first to last, span no more
/// than `BATCH_STAGGER`.
pub(super) fn milled(stagger: f64, count: usize) -> f64 {
    if count > 2 && stagger > 0.0 {
        #[allow(clippy::cast_precision_loss)]
        let capped = BATCH_STAGGER / (count - 1) as f64;
        stagger.min(capped)
    } else {
        stagger
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{card, fly};
    use super::super::timing_of;
    use crate::protocol::{Side, Why, ZoneName};
    use crate::script::{Act, Table};

    /// Cards exiled from a library in one beat stagger no longer than a batch of draws in all, as
    /// a graveyard's do: Doomsday exiles all but five cards of a library at once. A library's cards
    /// drawn keep their stagger.
    #[test]
    fn a_library_exiled_in_one_beat_compresses_its_stagger() {
        let main = Table::empty(20);
        let exiled: Vec<Act> = (1..=40)
            .map(|slot| {
                fly(
                    ZoneName::Library,
                    Why::Exile,
                    card(slot, ZoneName::Exile, Side::You),
                )
            })
            .collect();
        let refs: Vec<&Act> = exiled.iter().collect();
        let one = timing_of(&exiled[0], &main, None, &[&exiled[0]]).stagger;
        let batch = timing_of(&exiled[0], &main, None, &refs).stagger;
        assert!(batch < one, "{batch} of {one}");
        assert!(batch * 39.0 <= 1500.0, "{batch}");
    }

    /// Cards milled from a library in one beat stagger no longer than 1.5 s in all, so a
    /// sixty-card mill does not take twenty-four seconds; three milled cards keep their stagger.
    #[test]
    fn a_library_milled_in_one_beat_compresses_its_stagger() {
        let main = Table::empty(20);
        let milled = |n: u16| -> Vec<Act> {
            (1..=n)
                .map(|slot| {
                    fly(
                        ZoneName::Library,
                        Why::Mill,
                        card(slot, ZoneName::Graveyard, Side::You),
                    )
                })
                .collect()
        };
        let sixty = milled(60);
        let refs: Vec<&Act> = sixty.iter().collect();
        let batch = timing_of(&sixty[0], &main, None, &refs).stagger;
        assert!(batch * 59.0 <= 1500.0, "{batch}");
        let three = milled(3);
        let refs: Vec<&Act> = three.iter().collect();
        let one = timing_of(&three[0], &main, None, &[&three[0]]).stagger;
        assert!((timing_of(&three[0], &main, None, &refs).stagger - one).abs() < f64::EPSILON);
    }
}
