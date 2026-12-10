//! Life valuation and swing-back damage estimation for the combat planner (`combat.rs`).

use vellum_engine::card::{Keywords, Types};
use vellum_engine::{Layout, Seat, State};

/// What life is worth: each point 2, 10 more each of the last 10, and 15 more each of the
/// last 5, where one trick or loot away from dead.
pub(super) fn life(l: i64) -> i64 {
    let l = l.max(0);
    l.saturating_mul(2)
        .saturating_add(l.min(10).saturating_mul(10))
        .saturating_add(l.min(5).saturating_mul(15))
}

/// The damage the creatures of `foe`, an opponent of `me`, could deal `me` attacking next turn, each of our
/// creatures blocking one of them it could block, the strongest first: our untapped ones, or
/// with `untap`, all of them. With `fragile`, the opponent removes one of our blockers first,
/// as they will when one more blocker is all that keeps us alive.
pub(super) fn swing_back<L: Layout>(
    s: &State<L>,
    me: Seat,
    foe: Seat,
    untap: bool,
    fragile: bool,
) -> i64 {
    use vellum_engine::{Number as _, SignedNumber as _};
    let creature = |slot: L::Slot| s.derived(slot).types.intersects(Types::CREATURE);
    let flies = |slot: L::Slot, k: Keywords| s.derived(slot).keywords.intersects(k);
    let mut attackers: Vec<(i32, bool, u64)> = s
        .battlefield()
        .iter()
        .copied()
        .filter(|&a| s.controller(a) == foe && creature(a) && { s.derived(a).power } > L::Pt::ZERO)
        .map(|a| {
            (
                s.derived(a).power.to_i32_saturating(),
                flies(a, Keywords::FLYING),
                s.multiplicity(a),
            )
        })
        .collect();
    attackers.sort_unstable_by_key(|a| std::cmp::Reverse((a.0, a.1)));
    let mut blockers: Vec<(bool, u64)> = s
        .battlefield()
        .iter()
        .copied()
        .filter(|&b| s.controller(b) == me && creature(b) && (untap || !s.object(b).is_tapped()))
        .map(|b| {
            (
                flies(b, Keywords::FLYING.union(Keywords::REACH)),
                s.multiplicity(b),
            )
        })
        .collect();
    if fragile && !blockers.is_empty() {
        // The best of them: one that blocks fliers too, if any.
        let i = blockers.iter().position(|&(reach, _)| reach).unwrap_or(0);
        blockers[i].1 -= 1;
        if blockers[i].1 == 0 {
            blockers.swap_remove(i);
        }
    }
    let mut damage: i64 = 0;
    for (power, flying, mut atk_count) in attackers {
        while atk_count > 0 {
            if let Some(i) = blockers.iter().position(|&(reach, _)| reach || !flying) {
                let blocked = atk_count.min(blockers[i].1);
                atk_count -= blocked;
                blockers[i].1 -= blocked;
                if blockers[i].1 == 0 {
                    blockers.swap_remove(i);
                }
            } else {
                let mult = i64::try_from(atk_count).unwrap_or(i64::MAX);
                damage = damage.saturating_add(i64::from(power).saturating_mul(mult));
                break;
            }
        }
    }
    damage
}

/// Total power of `foe`'s creatures on the battlefield, weighted by stack multiplicity.
pub(super) fn clock_damage<L: Layout>(s: &State<L>, foe: Seat) -> i64 {
    s.battlefield()
        .iter()
        .filter(|&&c| s.controller(c) == foe && s.derived(c).types.intersects(Types::CREATURE))
        .map(|&c| {
            let power = vellum_engine::Number::to_i64(s.derived(c).power).max(0);
            let mult = i64::try_from(s.multiplicity(c)).unwrap_or(i64::MAX);
            power.saturating_mul(mult)
        })
        .fold(0i64, i64::saturating_add)
}
