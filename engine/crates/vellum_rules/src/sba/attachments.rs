//! Attachments the state-based actions undo without moving them: an Equipment attached
//! illegally, and a bestowed Aura that is unattached or attached illegally.
//!
//! Implements: CR 310.10, CR 702.103f, CR 702.103g, CR 704.5n, CR 704.5p

use vellum_kernel::Attachment;

use crate::actions::attach;
use crate::bitboard::Bitboard;
use crate::card::{Subtype, Types};
use crate::layout::Layout;
use crate::state::State;
use crate::table::GameTable;

use super::illegal_aura;

/// The Equipment attached to a permanent that may not be equipped by it
/// ([CR 704.5n](https://yawgatog.com/resources/magic-rules/#R7045n)): "If an Equipment or
/// Fortification is attached to an illegal permanent or to a player, it becomes unattached
/// from that permanent or player. It remains on the battlefield." What may stay equipped is
/// `attach::may_stay_equipped`'s (see CR 301.5c). An Equipment whose creature left the battlefield is
/// already attached to nothing (`zone::leave` detaches it).
///
/// With them, the bestowed Auras that are unattached or attached illegally, which cease to be
/// bestowed and stay on the battlefield as creatures rather than go to the graveyard
/// ([CR 702.103f]): "If a bestowed Aura becomes unattached, it ceases to be bestowed. If a
/// bestowed Aura is attached to an illegal object or player, it becomes unattached and ceases
/// to be bestowed. This is an exception to rule 704.5m." That includes one that phases in
/// unattached ([CR 702.103g]): "If a bestowed Aura phases in unattached, it ceases to be
/// bestowed." `perform` turns each to its printed face.
///
/// [CR 310.10]: https://yawgatog.com/resources/magic-rules/#R31010
/// [CR 702.103f]: https://yawgatog.com/resources/magic-rules/#R702103f
/// [CR 704.5p]: https://yawgatog.com/resources/magic-rules/#R7045p
/// [CR 702.103g]: https://yawgatog.com/resources/magic-rules/#R702103g
#[cold]
#[inline(never)]
pub(super) fn attached_illegally<L: Layout>(s: &State<L>, t: &GameTable) -> Bitboard<L::Slot> {
    let mut loose = Bitboard::EMPTY;
    for (slot, d) in s.permanents_with_derived() {
        // A battle is never attached, even an Aura or Equipment one, as [CR 704.5p] says: "If a
        // battle or creature is attached to an object or player, it becomes unattached and
        // remains on the battlefield." And [CR 310.10]: "A battle can't be attached to players
        // or permanents, even if it is also an Aura, Equipment, or Fortification."
        if d.types.contains(Types::BATTLE) {
            if s.object(slot).attachment().is_some() {
                loose.insert(slot);
            }
            continue;
        }
        // An Aura's is CR 704.5m's, above, unless it is bestowed.
        if t.subtypes().has(Subtype::Aura).of(d.subtypes) {
            if s.bestowed(t, slot) && illegal_aura(s, t, slot) {
                loose.insert(slot);
            }
            continue;
        }
        let Some(host) = s.object(slot).attachment() else {
            continue;
        };
        // An Equipment that lost the subtype is an object that may equip nothing (see
        // CR 301.5c).
        if match host {
            Attachment::Player(_) => true,
            Attachment::Object(host) => !attach::may_stay_equipped(s, t, slot, host),
        } {
            loose.insert(slot);
        }
    }
    loose
}
