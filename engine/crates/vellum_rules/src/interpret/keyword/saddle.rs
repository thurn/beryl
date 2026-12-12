//! Becoming saddled ([CR 702.171]).
//!
//! Saddled is a status of the permanent (`ObjectMarks::SADDLED` in its `Memo::Marks`), which
//! ends at end of turn or as it leaves the battlefield, and which no copy effect copies, since
//! a copy reads only copiable values.
//!
//! [CR 702.171]: https://yawgatog.com/resources/magic-rules/#R702171

use vellum_card::Objects;
use vellum_kernel::memos::ObjectMarks;

use crate::bitboard::Bitboard;
use crate::continuous::layers;
use crate::fixed::Full;
use crate::interpret::{Outcome, Run};
use crate::layout::Layout;

/// [`KeywordEffect::BecomeSaddled`](vellum_card::KeywordEffect::BecomeSaddled): each of the
/// permanents `objects` names becomes saddled ([CR 702.171b]): "Only permanents can be or
/// become saddled. Once a permanent has become saddled, it stays saddled until the end of the
/// turn or it leaves the battlefield." An object no longer on the battlefield is not affected,
/// and one already saddled stays so. The layers are refreshed, so that a static ability that
/// asks whether the permanent is saddled applies at once. The outcome is the permanents that
/// became saddled.
///
/// [CR 702.171b]: https://yawgatog.com/resources/magic-rules/#R702171b
pub(super) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
) -> Result<Outcome<L>, Full> {
    let mut permanents = run.permanents(objects);
    let game = run.game();
    let mut became = Bitboard::EMPTY;
    while let Some(permanent) = game.state.next_permanent(&mut permanents) {
        let slot = permanent.slot();
        if !game.state.marks(slot).contains(ObjectMarks::SADDLED) {
            game.state.mark(slot, ObjectMarks::SADDLED)?;
            became.insert(slot);
        }
    }
    if !became.is_empty() {
        layers::refresh(game.state, game.table, game.sink)?;
    }
    Ok(Outcome::acted_on(game.state, became))
}
