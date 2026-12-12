//! The attacker's keywords that limit which creatures may block it, besides flying and
//! shadow: landwalk, fear, intimidate, skulk and horsemanship
//! ([`Keywords::LIMITS_BLOCKERS`]). Each is a restriction checked as blockers are declared
//! (see [CR 509.1b]), read from the layer results then: a change to either creature's power,
//! colors or keywords after blockers are declared changes no block.
//!
//! [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
//!
//! Implements: CR 702.13b, CR 702.14c, CR 702.31b, CR 702.36b, CR 702.118b

use crate::card::{Colors, Keywords, Types};
use crate::layout::Layout;
use crate::state::{AttackTarget, State};
use crate::table::GameTable;

/// Whether the attacker's keywords in `evasion` forbid `blocker` to block it: its landwalk
/// (see [`landwalks`]), fear, intimidate, skulk or horsemanship, read from the layer results
/// as blockers are declared (see CR 509.1b). Most attackers have none of these, and
/// [`super::can_block`] tests that with one AND before it calls this, which it does for each
/// blocker and attacker, so the tests are out of line.
///
/// [CR 702.36b](https://yawgatog.com/resources/magic-rules/#R70236b): "A creature with fear
/// can't be blocked except by artifact creatures and/or black creatures."
///
/// [CR 702.13b](https://yawgatog.com/resources/magic-rules/#R70213b): "A creature with
/// intimidate can't be blocked except by artifact creatures and/or creatures that share a color
/// with it." A colorless attacker shares no color with any creature, so only artifact creatures
/// may block it.
///
/// [CR 702.118b](https://yawgatog.com/resources/magic-rules/#R702118b): "A creature with skulk
/// can't be blocked by creatures with greater power."
///
/// [CR 702.31b](https://yawgatog.com/resources/magic-rules/#R70231b): "A creature with
/// horsemanship can't be blocked by creatures without horsemanship. A creature with
/// horsemanship can block a creature with or without horsemanship." The second sentence needs
/// nothing here: horsemanship on a blocker restricts nothing.
#[cold]
#[inline(never)]
pub(super) fn evaded<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    evasion: Keywords,
    target: AttackTarget<L>,
    attacker: L::Slot,
    blocker: L::Slot,
) -> bool {
    if evasion.intersects(Keywords::ANY_LANDWALK) && landwalks(s, t, evasion, target) {
        return true;
    }
    let (a, b) = (s.derived(attacker), s.derived(blocker));
    let artifact = b.types.contains(Types::ARTIFACT);
    (evasion.contains(Keywords::FEAR) && !artifact && !b.colors.contains(Colors::BLACK))
        || (evasion.contains(Keywords::INTIMIDATE) && !artifact && !b.colors.intersects(a.colors))
        || (evasion.contains(Keywords::SKULK) && { b.power } > { a.power })
        || (evasion.contains(Keywords::HORSEMANSHIP)
            && !b.keywords.contains(Keywords::HORSEMANSHIP))
}

/// Whether an attacker with the keywords `walk`, attacking `target`, can't be blocked for its
/// landwalk ([CR 702.14c]): "A creature with landwalk can't be blocked as long as the defending
/// player controls at least one land with the specified land type (as in “islandwalk”)". The
/// defending player is the one attacked, the controller of the planeswalker attacked, or the
/// protector of the battle attacked (see CR 310.9d).
///
/// [CR 702.14c]: https://yawgatog.com/resources/magic-rules/#R70214c
fn landwalks<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    walk: Keywords,
    target: AttackTarget<L>,
) -> bool {
    let defending = match target {
        AttackTarget::Player(player) => player,
        AttackTarget::Planeswalker(walker) => s.controller(walker),
        AttackTarget::Battle(battle) => match s.protector(battle) {
            Some(protector) => protector,
            None => return false,
        },
        AttackTarget::Removed => return false,
    };
    Keywords::LANDWALK
        .iter()
        .filter(|&&(keyword, _)| walk.contains(keyword))
        .any(|&(_, subtype)| {
            let has = t.subtypes().has(subtype);
            s.permanents_with_derived().any(|(_, d)| {
                d.controller == defending && d.types.contains(Types::LAND) && has.of(d.subtypes)
            })
        })
}
