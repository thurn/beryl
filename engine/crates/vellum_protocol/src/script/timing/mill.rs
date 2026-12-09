//! A run of milled cards has one library glow and one closing burst.

use super::{Act, Edge, StepTiming};
use crate::protocol::{Side, Why, ZoneName};

pub(super) fn library(act: &Act) -> Option<Side> {
    match act {
        Act::Fly {
            from: ZoneName::Library,
            why: Why::Mill,
            object,
            ..
        } if object.zone == ZoneName::Graveyard => Some(object.zone_side.unwrap_or(object.owner)),
        _ => None,
    }
}

/// Out of the mill effects in the timing data, keep the start effect at the first flight
/// and the burst after the last flight. Only one glow persists across the stagger.
pub(super) fn group(beat: &[&Act], index: usize, timing: &mut StepTiming) {
    let Some(pile) = library(beat[index]) else {
        return;
    };
    let same = |act: &&Act| library(act) == Some(pile);
    let previous = index.checked_sub(1).and_then(|i| beat.get(i));
    let first = !previous.is_some_and(same);
    let following = &beat[index + 1..];
    let last = !following.first().is_some_and(same);
    timing.effects.retain_mut(|effect| match effect.when {
        Edge::Start if first => {
            let flights_after = u32::try_from(following.iter().take_while(|act| same(act)).count())
                .expect("a beat has at most one mill flight per object slot");
            effect.duration = Some(timing.duration + f64::from(flights_after) * timing.stagger);
            true
        }
        Edge::Start => false,
        Edge::End => last,
    });
}

#[cfg(test)]
mod tests {
    use super::super::tests::{card, fly, player};
    use super::super::time_script;
    use super::*;
    use crate::script::{Script, Step, Table};

    #[test]
    fn four_milled_cards_share_one_glow_between_the_first_and_last_flight() {
        for side in [Side::You, Side::Opponent] {
            let steps = (1..=4)
                .map(|slot| Step {
                    act: fly(
                        ZoneName::Library,
                        Why::Mill,
                        card(slot, ZoneName::Graveyard, side),
                    ),
                    cause: None,
                })
                .collect();
            let script = Script {
                beats: vec![steps],
                ..Script::default()
            };
            let timings = time_script(&script, &Table::empty(20));
            assert!(timings.iter().all(|t| t.case.as_deref() == Some("mill")));
            assert!(
                timings
                    .iter()
                    .all(|t| (t.stagger - 400.0).abs() < f64::EPSILON)
            );
            let [start] = timings[0].effects.as_slice() else {
                panic!("the first flight should only start the glow");
            };
            assert_eq!(start.name, "mill");
            assert_eq!(start.when, Edge::Start);
            assert_eq!(start.on, Some(player(side)));
            assert_eq!(start.duration, Some(1700.0));
            assert!(timings[1..3].iter().all(|t| t.effects.is_empty()));
            let [end] = timings[3].effects.as_slice() else {
                panic!("the last flight should only finish the glow");
            };
            assert_eq!(end.name, "mill-end");
            assert_eq!(end.when, Edge::End);
            assert_eq!(end.on, Some(player(side)));
        }
    }
}
