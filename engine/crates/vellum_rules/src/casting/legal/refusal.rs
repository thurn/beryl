//! Why a player may not cast a card at priority now, which the client shows when the card is
//! clicked: the way of casting it that passes the most of the checks the priority options make.
//!
//! Implements: none. Reruns the checks of the casting rules (CR 601.3) to name the one a card fails.

use crate::bitboard::Bitboard;
use crate::card::{Face, FaceIx, ObjectAbility, Types};
use crate::continuous::rule_change;
use crate::decision::Refusal;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{RuleKind, State, Zone};
use crate::table::{Capability, GameTable};

use super::super::costs::{From, foretold_sets, option_sets};
use super::super::start;
use super::super::timing::instant_speed;
use super::activation::activatable;
use super::ways::{Ways, free_as_instant, free_by_rule};
use super::{Situation, preparation, refused, special};

/// Keeps in `most` whichever of it and `r` got further through [`refused`]'s checks, which
/// run in the order of `progress`.
pub(super) fn keep_furthest<L: Layout>(most: &mut Option<Refusal<L>>, r: Refusal<L>) {
    let progress = |r| match r {
        Refusal::Timing { .. }
        | Refusal::LandPlayed
        | Refusal::Tapped
        | Refusal::SummoningSickness
        | Refusal::CantAttack
        | Refusal::DefenderNeeds(_) => 0,
        Refusal::Mana => 1,
        Refusal::Cost => 2,
        Refusal::Target => 3,
    };
    if most.is_none_or(|m| progress(r) > progress(m)) {
        *most = Some(r);
    }
}

/// Why `player` may not cast the card in `slot` at priority now: the refusal of the way of
/// casting it, by face and casting options, that passes the most checks, or `land`, why they
/// may not play it as a land, if that passes as many. None if one way is legal, if they may
/// activate one of its abilities where it lies (cycling from a hand), or if the card has no
/// face to cast and `land` is none.
#[allow(
    clippy::disallowed_methods,
    reason = "reads each face the card may be cast as"
)]
pub(crate) fn refusal<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    land: Option<Refusal<L>>,
) -> Result<Option<Refusal<L>>, Full> {
    let now = Situation::of(player);
    if activates_now(s, t, &now, slot) {
        return Ok(None);
    }
    let Some(def) = s.card_def(t, slot) else {
        return if s.prepare_spells_for(player).contains(slot) {
            preparation::refusal(s, t, &now, slot)
        } else {
            Ok(land)
        };
    };
    let zone = s.object(slot).zone();
    if zone == Zone::Exile
        && !def
            .face_ixs()
            .any(|face| start::permission(s, player, slot, face).is_some())
    {
        return Ok(Some(Refusal::Timing { by: None }));
    }
    let ways = Ways::of(s, t, player, slot, From::Priority);
    let in_own_hand = zone == Zone::Hand && s.object(slot).owner() == Some(player);
    let mut most = land;
    for f in def.face_ixs() {
        let face = def.face(f);
        if !face.playable() || face.types.intersects(Types::LAND) {
            continue;
        }
        let ways = if ways.on_adventure && f == FaceIx::BACK {
            ways.back(s, player, slot)
        } else {
            ways
        };
        let from = ways.from(From::Priority);
        for (costs, increase, plain) in ways.option_sets(face, in_own_hand, |condition| {
            crate::interpret::holds_for(s, t, slot, player, condition)
        }) {
            if plain && !ways.permitted(s, t, player, slot, face, costs) {
                keep_furthest(&mut most, Refusal::Timing { by: None });
                continue;
            }
            let Some(r) = refused(s, t, &now, slot, f, costs, from, increase) else {
                return Ok(None);
            };
            keep_furthest(&mut most, r);
        }
        if ways.foretold() {
            match foretold_refusal(s, t, &now, slot, f, face, ways, from) {
                None => return Ok(None),
                Some(r) => keep_furthest(&mut most, r),
            }
        }
        if t.can(Capability::AlternativeCostRule)
            && ways.may_be_free()
            && free_by_rule(s, t, player, slot, face)
        {
            for costs in option_sets::<false>(face, true, || in_own_hand, |_| false) {
                let costs = costs.with_free();
                if !ways.permitted(s, t, player, slot, face, costs) {
                    continue;
                }
                let free = from.without_paying();
                let Some(r) = refused(s, t, &now, slot, f, costs, free, ways.increase) else {
                    return Ok(None);
                };
                keep_furthest(&mut most, r);
            }
        }
    }
    for (face, costs) in special::casts(s, t, player, slot, def, ways) {
        let from = ways.from(From::Priority);
        let Some(r) = refused(s, t, &now, slot, face, costs, from, ways.increase) else {
            return Ok(None);
        };
        keep_furthest(&mut most, r);
    }
    // Only sorcery speed, where a face could be cast at instant speed but for the limit.
    if most == Some(Refusal::Timing { by: None }) {
        let instant = (def.face_ixs().map(|f| def.face(f))).find(|face| {
            face.playable()
                && (instant_speed(s, t, face, player)
                    || (ways.may_be_free() && free_as_instant(s, t, player, slot, face)))
        });
        if let Some(face) = instant {
            let limit = RuleKind::CastOnlyAsSorcery;
            most = Some(Refusal::Timing {
                by: rule_change::maker(s, t, limit, player, face)
                    .and_then(|slot| s.permanent_at(slot)),
            });
        }
    }
    now.complete()?;
    Ok(most)
}

/// Whether the priority holder may activate one of the abilities of the object in `slot` now,
/// as [`activation_options`] would offer it: a card refused every way of being cast or played
/// may still be clicked for this. see CR 117.1b: "A player may activate an activated ability
/// any time they have priority."
fn activates_now<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L>,
    slot: L::Slot,
) -> bool {
    let facts = s.definition(slot).facts(t);
    if !facts.activates() {
        return false;
    }
    let prohibited = rule_change::prohibitions(s, t, now.player);
    if !prohibited.is_empty()
        && rule_change::unprohibited(s, t, prohibited, now.player, Bitboard::single(slot))
            .is_empty()
    {
        return false;
    }
    let lost = !s.has_every_ability(slot);
    (facts.activated().map(ObjectAbility::Own))
        .any(|ability| (!lost || s.has(slot, ability)) && activatable(s, t, now, slot, ability))
}

/// The furthest refusal among the casts of a foretold card's `face` for its foretell cost
/// ([`foretold_sets`]), or `None` when one of them may be cast. Out of line: only a
/// foretold card comes here.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn foretold_refusal<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    slot: L::Slot,
    f: FaceIx,
    face: &Face,
    ways: Ways,
    from: From,
) -> Option<Refusal<L>> {
    let player = now.player;
    let mut most = Some(Refusal::Timing { by: None });
    if !start::foretold(s, player, slot, f) {
        return most;
    }
    for costs in foretold_sets(face, |condition| {
        crate::interpret::holds_for(s, t, slot, player, condition)
    }) {
        keep_furthest(
            &mut most,
            refused(s, t, now, slot, f, costs, from, ways.increase)?,
        );
    }
    most
}
