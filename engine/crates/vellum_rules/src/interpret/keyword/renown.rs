//! Becoming renowned ([CR 702.112]).
//!
//! Renowned is a status of the permanent (`ObjectMarks::RENOWNED` in its `Memo::Marks`), which
//! ends as it leaves the battlefield and which no copy effect copies, since a copy reads only
//! copiable values.
//!
//! [CR 702.112]: https://yawgatog.com/resources/magic-rules/#R702112

use vellum_card::Objects;

use crate::bitboard::Bitboard;
use crate::continuous::layers;
use crate::fixed::Full;
use crate::interpret::{Outcome, Run};
use crate::layout::Layout;
use vellum_kernel::memos::ObjectMarks;

/// [`KeywordEffect::BecomeRenowned`](vellum_card::KeywordEffect::BecomeRenowned): each of the
/// permanents `objects` names becomes renowned ([CR 702.112b]): "Only permanents can be or
/// become renowned. Once a permanent becomes renowned, it stays renowned until it leaves the
/// battlefield. Renowned is neither an ability nor part of the permanent’s copiable values." An
/// object no longer on the battlefield is not affected. The layers are refreshed, so that a
/// static ability that asks whether the permanent is renowned applies at once. The outcome is
/// the permanents that became renowned.
///
/// [CR 702.112b]: https://yawgatog.com/resources/magic-rules/#R702112b
pub(super) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
) -> Result<Outcome<L>, Full> {
    let mut permanents = run.permanents(objects);
    let game = run.game();
    let mut became = Bitboard::EMPTY;
    while let Some(permanent) = game.state.next_permanent(&mut permanents) {
        let slot = permanent.slot();
        if !game.state.marks(slot).contains(ObjectMarks::RENOWNED) {
            game.state.mark(slot, ObjectMarks::RENOWNED)?;
            became.insert(slot);
        }
    }
    if !became.is_empty() {
        layers::refresh(game.state, game.table, game.sink)?;
    }
    Ok(Outcome::acted_on(game.state, became))
}
