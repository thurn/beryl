//! Casting and battlefield entry prohibitions that depend on the source zone.

use vellum_card::Governed;

use crate::card::{Face, FaceIx, Words};
use crate::filter::Evaluate;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{RuleKind, Rules, State, Zone};
use crate::table::GameTable;

use super::accepts;

/// A casting permission loses to a prohibition (see CR 601.3): "no rule or effect
/// prohibits that player from casting it." Use the face being cast and the card's current zone.
#[inline]
pub(crate) fn prohibits_cast_from_zone<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    face: &Face,
) -> bool {
    let kind = t.rules_of(RuleKind::CantCastFromZone);
    !kind.is_empty()
        && cast_from_zone(
            t,
            s.rules_for(player).common(kind),
            s.object(slot).zone(),
            face,
        )
}

#[cold]
#[inline(never)]
fn cast_from_zone(t: &GameTable, rules: Rules, from: Zone, face: &Face) -> bool {
    rules.iter().any(|id| {
        matches!(t.rule(id).what, Governed::CastFromZone { zones, spells }
            if zones.contains(from) && accepts(spells, face, 0))
    })
}

/// Whether a prohibition applies to the card before it moves (see CR 101.2):
/// "the 'can't' effect takes precedence."
#[inline]
pub(crate) fn prohibits_enter_from_zone<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    from: Zone,
    controller: Option<Seat>,
) -> bool {
    let kind = t.rules_of(RuleKind::CantEnterFromZone);
    !kind.is_empty() && enter_from_zone(s, t, kind, slot, from, controller)
}

/// Read the card's characteristics before applying its own enters replacement effects.
#[inline]
pub(crate) fn prohibits_entry_move<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    slot: L::Slot,
    from: Zone,
    controller: Option<Seat>,
    face: FaceIx,
) -> bool {
    let kind = t.rules_of(RuleKind::CantEnterFromZone);
    !kind.is_empty() && entry_move(s, t, kind, slot, from, controller, face)
}

#[cold]
#[inline(never)]
fn entry_move<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    kind: Rules,
    slot: L::Slot,
    from: Zone,
    controller: Option<Seat>,
    face: FaceIx,
) -> bool {
    let prohibited = |state: &State<L>| enter_from_zone(state, t, kind, slot, from, controller);
    if face == FaceIx::DOWN {
        s.read_as_face_down(slot, prohibited)
    } else {
        prohibited(s)
    }
}

#[cold]
#[inline(never)]
fn enter_from_zone<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    kind: Rules,
    slot: L::Slot,
    from: Zone,
    controller: Option<Seat>,
) -> bool {
    let Some(player) = controller.or_else(|| s.object(slot).owner()) else {
        return false;
    };
    s.rules_for(player).common(kind).iter().any(|id| {
        matches!(t.rule(id).what, Governed::EnterFromZone { objects, from: zones }
            if zones.contains(from) && objects.matches(s, t, slot, player, &Words::NONE))
    })
}
