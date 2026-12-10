//! Blocker branch-and-bound solver for blocker picks and targets (see
//! [CR 509.1b], see [CR 509.1c], [CR 702.111b]).
//!
//! [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
//! [CR 509.1c]: https://yawgatog.com/resources/magic-rules/#R5091c
//! [CR 702.111b]: https://yawgatog.com/resources/magic-rules/#R702111b
//!
//! Implements: none. Blocker search helper for `combat::requirements`.

use super::{block_limit, cant_block_alone, is_blockable};
use crate::bitboard::Bitboard;
use crate::card::Keywords;
use crate::combat::defenders::counts_against;
use crate::combat::{can_block, has};
use crate::continuous::combat_rules::{blocks_only_allows, combat_rules_on};
use crate::engine::collapse;
use crate::layout::Layout;
use crate::state::{RuleKind, Rules, State};
use crate::table::GameTable;
use vellum_card::Governed;

mod search;
mod single;
use search::best_block;
use single::SingleAttacker;

/// A proposed block: the blocker and the attacker it blocks.
type BlockPair<S> = (S, S);

/// Menace sets a minimum of two blockers (CR 702.111b: "A creature with menace
/// can't be blocked except by two or more creatures."). All restrictions apply, so
/// the strongest minimum governs a blocked attacker (see CR 509.1b).
#[cold]
#[inline(never)]
fn minimum_blockers<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    attacker: L::Slot,
    minimum: Rules,
) -> u16 {
    let menace = if has(s, attacker, Keywords::MENACE) {
        2
    } else {
        1
    };
    minimum
        .iter()
        .map(|id| {
            let Governed::BlockedByAtLeast { blockers, .. } = t.rule(id).what else {
                unreachable!("a rule requiring a minimum number of blockers");
            };
            u16::from(blockers)
        })
        .fold(menace, u16::max)
}

/// Whether the blocker in `slot` counts when `player`'s blocks are checked: one of their own
/// (see CR 802.4b).
fn counts_as_blocker<L: Layout>(s: &State<L>, slot: L::Slot, player: crate::ids::Seat) -> bool {
    s.defending_players().count() == 1 || s.controller(slot) == player
}

/// The attackers and already declared blockers, which are the same for every proposed pick.
pub(super) struct BlockBoard<L: Layout> {
    pub(super) attackers: Bitboard<L::Slot>,
    tracked: Vec<(L::Slot, TrackedAttacker)>,
    plain: Bitboard<L::Slot>,
    declared: Bitboard<L::Slot>,
    limit: u16,
    has_alone_rule: bool,
}

impl<L: Layout> BlockBoard<L> {
    #[cold]
    #[inline(never)]
    /// The board of `player`'s declaration of blockers, which ignores creatures attacking
    /// other players and blockers other players control (see CR 802.4b).
    pub(super) fn of(s: &State<L>, t: &GameTable, player: crate::ids::Seat) -> Self {
        let limit = block_limit(s, t, player);
        let must_block = t.rules_of(RuleKind::MustBlock);
        let must_be_blocked = t.rules_of(RuleKind::MustBeBlocked);
        let minimum = t.rules_of(RuleKind::BlockedByAtLeast);
        let kinds = must_block.union(must_be_blocked).union(minimum);
        let mut board = Self {
            attackers: Bitboard::EMPTY,
            tracked: Vec::new(),
            plain: Bitboard::EMPTY,
            declared: Bitboard::EMPTY,
            limit: u16::from(limit),
            has_alone_rule: !t.rules_of(RuleKind::Alone).is_empty(),
        };
        for &slot in s.battlefield() {
            let object = s.object(slot);
            if object.is_blocking() && counts_as_blocker(s, slot, player) {
                board.declared.insert(slot);
            }
            if !is_blockable(object.attack_target()) || !counts_against(s, slot, player) {
                continue;
            }
            board.attackers.insert(slot);
            let rules = if kinds.is_empty() {
                Rules::NONE
            } else {
                combat_rules_on(s, t, slot)
            };
            let mb = u16::try_from(rules.common(must_block).iter().count()).unwrap_or(u16::MAX);
            let mbb =
                u16::try_from(rules.common(must_be_blocked).iter().count()).unwrap_or(u16::MAX);
            let minimum = minimum_blockers(s, t, slot, rules.common(minimum));
            if mb != 0 || mbb != 0 || minimum > 1 {
                board.tracked.push((
                    slot,
                    TrackedAttacker {
                        mb,
                        mbb,
                        minimum,
                        already: 0,
                    },
                ));
            } else {
                board.plain.insert(slot);
            }
        }
        for (attacker, data) in &mut board.tracked {
            data.already = u16::try_from(
                board
                    .declared
                    .filter(|blocker| s.object(blocker).blocks(*attacker))
                    .count(),
            )
            .expect("all blockers fit on the battlefield");
        }
        board
    }

    /// Whether finishing now is legal and obeys the most requirements.
    fn can_finish(&self, s: &State<L>, t: &GameTable, goal: u8) -> bool {
        let count = self.declared.count();
        if count > u32::from(self.limit)
            || (count == 1
                && self.has_alone_rule
                && self.declared.any(|slot| cant_block_alone(s, t, slot)))
        {
            return false;
        }
        let mut obeyed = 0u16;
        for (_, attacker) in &self.tracked {
            if attacker.already != 0 {
                if attacker.already < attacker.minimum {
                    return false;
                }
                obeyed += attacker.mb * attacker.already + attacker.mbb;
            }
        }
        obeyed >= u16::from(goal)
    }

    /// The done option and candidate blockers from which a maximal declaration is reachable.
    #[cold]
    #[inline(never)]
    pub(super) fn options(
        &self,
        s: &State<L>,
        t: &GameTable,
        able: Bitboard<L::Slot>,
    ) -> (bool, Bitboard<L::Slot>) {
        let count = self.declared.count();
        if self.tracked.is_empty() && !self.has_alone_rule {
            let able = self.within_limit(able);
            let kept = if t.rules_of(RuleKind::BlocksOnly).is_empty() {
                able
            } else {
                able.filter(|blocker| !self.legal_targets(s, t, blocker).is_empty())
            };
            return (count <= u32::from(self.limit), kept);
        }
        let solve = self.completions(s, t);
        let goal = solve(None, None).unwrap_or(0);
        let able = self.within_limit(able);
        let kept = able.filter(|blocker| {
            let targets = collapse(s, self.legal_targets(s, t, blocker));
            targets.any(|attacker| {
                solve(Some((blocker, attacker)), Some(goal)).is_some_and(|n| n >= goal)
            })
        });
        (self.can_finish(s, t, goal), kept)
    }

    /// The prospective targets for a chosen blocker that reach its best legal completion.
    #[cold]
    #[inline(never)]
    pub(super) fn targets(
        &self,
        s: &State<L>,
        t: &GameTable,
        blocker: L::Slot,
        attackers: Bitboard<L::Slot>,
    ) -> Bitboard<L::Slot> {
        let candidate = Bitboard::single(blocker);
        if !self.within_limit(candidate).contains(blocker) {
            return Bitboard::EMPTY;
        }
        if self.tracked.is_empty() && !self.has_alone_rule {
            return attackers;
        }
        let solve = self.completions(s, t);
        let mut best = None;
        let mut kept = Bitboard::EMPTY;
        for &attacker in s
            .battlefield()
            .iter()
            .filter(|&&slot| attackers.contains(slot))
        {
            let Some(score) = solve(Some((blocker, attacker)), None) else {
                continue;
            };
            if best.is_none_or(|n| score > n) {
                best = Some(score);
                kept = Bitboard::EMPTY;
            }
            if best == Some(score) {
                kept.insert(attacker);
            }
        }
        kept
    }

    /// Builds the data that even different proposed blocks can share.
    fn completions<'a>(
        &'a self,
        s: &'a State<L>,
        t: &'a GameTable,
    ) -> impl Fn(Option<BlockPair<L::Slot>>, Option<u8>) -> Option<u8> + 'a {
        let single = SingleAttacker::of(self, s, t);
        move |extra, goal| {
            if let Some(single) = &single {
                single.best(extra)
            } else {
                best_block(self, s, t, extra, goal)
            }
        }
    }

    fn within_limit(&self, able: Bitboard<L::Slot>) -> Bitboard<L::Slot> {
        match self.declared.count().cmp(&u32::from(self.limit)) {
            std::cmp::Ordering::Less => able,
            std::cmp::Ordering::Equal => able & self.declared,
            std::cmp::Ordering::Greater => Bitboard::EMPTY,
        }
    }

    pub(super) fn legal_targets(
        &self,
        s: &State<L>,
        t: &GameTable,
        blocker: L::Slot,
    ) -> Bitboard<L::Slot> {
        self.attackers.filter(|attacker| {
            !s.object(blocker).blocks(attacker) && can_block_restricted(s, t, blocker, attacker)
        })
    }
}

/// Whether one pair passes both ordinary evasion and the blocker's restrictions
/// (see CR 509.1b). The declaration as a whole may still need more blockers.
#[cold]
#[inline(never)]
fn can_block_restricted<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    blocker: L::Slot,
    attacker: L::Slot,
) -> bool {
    can_block(s, t, blocker, attacker) && blocks_only_allows(s, t, blocker, attacker)
}

/// An attacker with a blocking requirement or a restriction on its number of blockers.
#[derive(Clone, Copy)]
struct TrackedAttacker {
    mb: u16,
    mbb: u16,
    minimum: u16,
    already: u16,
}
