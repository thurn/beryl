//! Shroud, protection, and hexproof while choosing or rechecking targets.
//!
//! Implements: none. Filters targets under the rules declared by the parent module.

use vellum_card::{Colors, Keywords, TargetSpec};

use crate::PlayerSet;
use crate::bitboard::Bitboard;
use crate::continuous::rule_change;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::replacement::protection;
use crate::state::{ObjectRef, State, Zone};
use crate::table::{Capability, GameTable};

use super::{Itself, SpellPreview, player_matches};

/// Removes permanents with protection from the source (see CR 702.16b), with shroud
/// ([CR 702.18a]): “This permanent or player can’t be the target of spells or abilities.”, and
/// with hexproof when `you`, who control the spell or ability, are an opponent of the
/// permanent's controller ([CR 702.11b]): "“Hexproof” on a permanent means “This permanent
/// can’t be the target of spells or abilities your opponents control.”"
///
/// For a color variant ([CR 702.11d]), "This permanent can’t be the target of [quality]
/// spells your opponents control or abilities your opponents control from [quality] sources."
/// Shroud and ordinary hexproof apply even when the source is unavailable.
///
/// [CR 702.11d]: https://yawgatog.com/resources/magic-rules/#R70211d
/// [CR 702.11b]: https://yawgatog.com/resources/magic-rules/#R70211b
/// [CR 702.18a]: https://yawgatog.com/resources/magic-rules/#R70218a
#[cold]
#[inline(never)]
pub(super) fn targetable_objects<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    objects: Bitboard<L::Slot>,
    source: Option<ObjectRef<L>>,
    itself: Itself<L>,
    you: Seat,
) -> Bitboard<L::Slot> {
    let cast_face = match itself.preview {
        Some(SpellPreview::Cast(face)) => Some(face),
        Some(SpellPreview::Copy(_)) | None => None,
    };
    let objects = protection::targetable_by(
        s,
        t,
        objects,
        source.map(|r| r.slot),
        itself.spell,
        cast_face,
    );
    let shroud = t.can(Capability::Shroud);
    let hexproof = t.can(Capability::Hexproof);
    if !shroud && !hexproof {
        return objects;
    }
    objects.filter(|slot| {
        if s.permanent_at(slot).is_none() {
            return true;
        }
        let keywords = s.keywords(t, slot);
        if shroud && keywords.contains(Keywords::SHROUD) {
            return false;
        }
        if !hexproof || !s.opponents_of(s.controller(slot)).contains(you) {
            return true;
        }
        let colors = keywords.hexproof_colors();
        !keywords.contains(Keywords::HEXPROOF)
            && (colors.is_empty() || !colors.intersects(source_colors(s, t, source, itself)))
    })
}

/// The players the target spec and their rules let the spell or ability target.
#[inline]
pub(super) fn targetable_players<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    spec: &TargetSpec,
    you: Seat,
    itself: Itself<L>,
    source: Option<ObjectRef<L>>,
) -> PlayerSet {
    let players = s.players().filter(|p| player_matches(spec, p, you));
    rule_change::filter_player_targets(s, t, players, you, || source_colors(s, t, source, itself))
}

/// Whether the target spec accepts this player and their rules permit the target.
#[inline]
pub(super) fn player_targetable<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    spec: &TargetSpec,
    player: Seat,
    you: Seat,
    itself: Itself<L>,
    source: Option<ObjectRef<L>>,
) -> bool {
    player_matches(spec, player, you)
        && !rule_change::player_targeting_blocked(s, t, player, you, || {
            source_colors(s, t, source, itself)
        })
}

/// Reads the ability's source in its original zone, or as it last was there
/// (see [CR 608.2b]): "If the source of an ability has left the zone it was in, its
/// last known information is used during this process." A spell is read on the stack
/// or by the face being cast before it gets there (see CR 709.3b).
///
/// [CR 608.2b]: https://yawgatog.com/resources/magic-rules/#R6082b
#[cold]
#[inline(never)]
fn source_colors<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    source: Option<ObjectRef<L>>,
    itself: Itself<L>,
) -> Colors {
    if let Some(source) = source {
        let object = s.object(source.slot);
        return if s.is_current(source) && object.zone() != Zone::Nowhere && !object.is_phased_out()
        {
            s.colors(t, source.slot)
        } else {
            s.last_known(source)
                .map_or(Colors::NONE, |row| row.derived.colors)
        };
    }
    match (itself.preview, itself.spell) {
        (Some(SpellPreview::Copy(colors)), _) => colors,
        (Some(SpellPreview::Cast(face)), Some(slot)) => s.copiable(slot).turned(t, face).colors(t),
        (_, Some(spell)) => s.colors(t, spell),
        (_, None) => Colors::NONE,
    }
}
