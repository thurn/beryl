//! Following the chosen instructions of a modal spell.
//!
//! Implements: none. Follows the chosen modes in order.

use vellum_card::{Modal, SpecIx};

use crate::card::Flow;
use crate::game::Game;
use crate::layout::{Layout, Queue};
use crate::resolution::Resolution;
use crate::state::{DamageShares, TargetPlace, TargetPlaces, placed};

/// See [CR 608.2c]: "The controller of the spell or ability follows its instructions in the
/// order written." See CR 700.2d: "If a particular mode is chosen multiple times, the spell
/// is treated as if that mode appeared that many times in sequence." See [CR 608.2b]:
/// "Otherwise, the spell or ability will resolve normally. Illegal targets, if any,
/// won't be affected by parts of a resolving spell's effect for which they're illegal."
/// The spell's resolution has already checked whether it has any legal targets. Each
/// occurrence then runs its instructions with only its legal targets available.
///
/// [CR 608.2b]: https://yawgatog.com/resources/magic-rules/#R6082b
/// [CR 608.2c]: https://yawgatog.com/resources/magic-rules/#R6082c
#[cold]
#[inline(never)]
pub(super) fn resolve<'a, L: Layout>(
    game: &mut Game<'a, L>,
    resolution: &mut Resolution<'a, L>,
    modal: &'static Modal,
) -> Flow {
    let spell = resolution.entry.spell().expect("a modal spell");
    let picks = game.state.spell_modes(spell.slot);
    let targets = std::mem::take(&mut resolution.entry.targets);
    let legal = std::mem::take(&mut resolution.legal);
    let shares = std::mem::take(&mut resolution.damage_shares);
    let mut from = 0;
    for mode in modal.chosen(picks) {
        let to = from + mode.targets.len();
        resolution.entry.targets.clear();
        resolution.legal = TargetPlaces::default();
        resolution.damage_shares = DamageShares::default();
        resolution.mode_specs = Some(mode.targets);
        for (place, target) in placed(targets.as_slice()) {
            let spec = target.spec().index();
            if (from..to).contains(&spec) {
                let local_place = TargetPlace::new(resolution.entry.targets.len());
                let share = shares.get(place);
                if share != 0 {
                    resolution.damage_shares.record(local_place, share);
                }
                if legal.contains(place) {
                    resolution.legal.insert(local_place);
                }
                let local = SpecIx::new(u8::try_from(spec - from).expect("a spec within one mode"));
                // This is a subset of the original entry's targets.
                resolution
                    .entry
                    .targets
                    .push_bounded(target.with_spec(local));
            }
        }
        super::data(game, resolution, mode.effect)?;
        from = to;
    }
    Ok(())
}
