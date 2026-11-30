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
use crate::card::{Keywords, Types};
use crate::combat::{can_block, has};
use crate::continuous::combat_rules::{blocks_only_allows, combat_rules_on};
use crate::continuous::rule_change;
use crate::engine::collapse;
use crate::layout::Layout;
use crate::state::{RuleKind, Rules, State};
use crate::table::GameTable;
use beryl_card::Governed;

mod single;
use single::SingleAttacker;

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
    pub(super) fn of(s: &State<L>, t: &GameTable) -> Self {
        let limit = s
            .players_in_turn_order(s.defending_players())
            .next()
            .map_or(u8::MAX, |defender| block_limit(s, t, defender));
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
            if object.is_blocking() {
                board.declared.insert(slot);
            }
            if !is_blockable(object.attack_target()) {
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

/// A class of interchangeable undeclared blockers that each block at most one attacker.
struct NormalClass {
    tracked: Vec<usize>,
    can_block_plain: bool,
    alone: bool,
    count: u16,
    max_mb: u16,
}

/// A class of interchangeable undeclared blockers with `can_block_any_number`.
struct AnyClass {
    unrestricted: Vec<usize>,
    restricted: Vec<usize>,
    can_block_plain: bool,
    alone: bool,
    count: u16,
    unrestricted_mb: u16,
    restricted_mb: u16,
}

/// Branch-and-bound state for the blocker requirements search.
struct BlockSearch {
    attackers: Vec<TrackedAttacker>,
    normal: Vec<NormalClass>,
    any: Vec<AnyClass>,
    limit: u16,
    has_any_alone: bool,
    goal: Option<u16>,
    best: Option<u16>,
    /// Upper bound on total `MustBlock` gain from normal classes `idx..`.
    normal_suffix_max: Vec<u16>,
    /// Upper bound on total `MustBlock` gain from any-number classes `idx..`.
    any_suffix_max: Vec<u16>,
}

/// Maximum requirements a legal completion can obey with the proposed block already
/// declared. When given a goal, stop as soon as a legal completion reaches it.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_lines)]
fn best_block<L: Layout>(
    board: &BlockBoard<L>,
    s: &State<L>,
    t: &GameTable,
    extra_block: Option<BlockPair<L::Slot>>,
    goal: Option<u8>,
) -> Option<u8> {
    let limit = board.limit;
    let defending = s.defending_players();
    let mut tracked_attackers: Vec<_> = board
        .tracked
        .iter()
        .map(|&(slot, mut data)| {
            if let Some((blocker, attacker)) = extra_block
                && attacker == slot
                && !s.object(blocker).blocks(attacker)
            {
                data.already += 1;
            }
            data
        })
        .collect();

    let mut already_blockers_count = 0u16;
    let mut already_alone = false;
    let mut has_any_alone = false;
    let mut base_any_restricted = vec![0u16; tracked_attackers.len()];
    let mut normal: Vec<NormalClass> = Vec::new();
    let mut any: Vec<AnyClass> = Vec::new();

    let multiple = rule_change::multiple_blocks_possible(t);
    for (slot, derived) in s.permanents_with_derived() {
        let o = s.object(slot);
        let is_extra_blocker = extra_block.is_some_and(|(eb, _)| eb == slot);
        let is_blocking = o.is_blocking() || is_extra_blocker;
        if is_blocking {
            already_blockers_count += 1;
            let alone = board.has_alone_rule && cant_block_alone(s, t, slot);
            if already_blockers_count == 1 {
                already_alone = alone;
            }
            has_any_alone |= alone;
            // An already-blocking creature with `can_block_any_number` can still add blocks
            // without increasing `total_blockers`.
            if multiple
                && !o.is_tapped()
                && rule_change::can_block_any_number(s, t, slot)
                && !rule_change::cant_block(s, t, slot)
            {
                for (i, &(atk, _)) in board.tracked.iter().enumerate() {
                    let already_blocks = o.blocks(atk) || extra_block == Some((slot, atk));
                    if !already_blocks && can_block_restricted(s, t, slot, atk) {
                        if tracked_attackers[i].minimum > 1 {
                            base_any_restricted[i] += 1;
                        } else {
                            // Blocking a tracked attacker without a minimum is always free and optimal.
                            tracked_attackers[i].already += 1;
                        }
                    }
                }
            }
            continue;
        }
        if !defending.contains(derived.controller)
            || !derived.types.contains(Types::CREATURE)
            || o.is_tapped()
            || rule_change::cant_block(s, t, slot)
        {
            continue;
        }
        let mut tracked: Vec<usize> = Vec::new();
        for (i, &(atk, _)) in board.tracked.iter().enumerate() {
            if can_block_restricted(s, t, slot, atk) {
                tracked.push(i);
            }
        }
        let can_block_plain = board.plain.any(|atk| can_block_restricted(s, t, slot, atk));
        if tracked.is_empty() && !can_block_plain {
            continue;
        }
        let alone = board.has_alone_rule && cant_block_alone(s, t, slot);
        has_any_alone |= alone;
        let any_number = multiple && rule_change::can_block_any_number(s, t, slot);
        if any_number {
            let mut unrestricted = Vec::new();
            let mut restricted = Vec::new();
            for i in tracked {
                if tracked_attackers[i].minimum > 1 {
                    restricted.push(i);
                } else {
                    unrestricted.push(i);
                }
            }
            if let Some(existing) = any.iter_mut().find(|c| {
                c.unrestricted == unrestricted
                    && c.restricted == restricted
                    && c.can_block_plain == can_block_plain
                    && c.alone == alone
            }) {
                existing.count += 1;
            } else {
                let unrestricted_mb = unrestricted.iter().map(|&i| tracked_attackers[i].mb).sum();
                let restricted_mb = restricted.iter().map(|&i| tracked_attackers[i].mb).sum();
                any.push(AnyClass {
                    unrestricted,
                    restricted,
                    can_block_plain,
                    alone,
                    count: 1,
                    unrestricted_mb,
                    restricted_mb,
                });
            }
        } else {
            // Order tracked attackers by highest `MustBlock` first for tighter pruning.
            tracked.sort_unstable_by(|&a, &b| {
                tracked_attackers[b]
                    .mb
                    .cmp(&tracked_attackers[a].mb)
                    .then_with(|| tracked_attackers[b].mbb.cmp(&tracked_attackers[a].mbb))
                    .then_with(|| a.cmp(&b))
            });
            if let Some(existing) = normal.iter_mut().find(|c| {
                c.tracked == tracked && c.can_block_plain == can_block_plain && c.alone == alone
            }) {
                existing.count += 1;
            } else {
                let max_mb = tracked
                    .iter()
                    .map(|&i| tracked_attackers[i].mb)
                    .max()
                    .unwrap_or(0);
                normal.push(NormalClass {
                    tracked,
                    can_block_plain,
                    alone,
                    count: 1,
                    max_mb,
                });
            }
        }
    }

    if already_blockers_count > limit {
        return None;
    }

    // Sort normal classes with highest `max_mb` first so good solutions are found early.
    normal.sort_unstable_by_key(|a| std::cmp::Reverse(a.max_mb));

    let mut normal_suffix_max = vec![0u16; normal.len() + 1];
    for i in (0..normal.len()).rev() {
        normal_suffix_max[i] = normal_suffix_max[i + 1] + normal[i].count * normal[i].max_mb;
    }
    let mut any_suffix_max = vec![0u16; any.len() + 1];
    for i in (0..any.len()).rev() {
        any_suffix_max[i] =
            any_suffix_max[i + 1] + any[i].count * (any[i].unrestricted_mb + any[i].restricted_mb);
    }

    let mut counts: Vec<u16> = tracked_attackers.iter().map(|a| a.already).collect();
    let mut any_restricted = base_any_restricted;
    let mut any_chosen_restricted_only: Vec<usize> = Vec::new();
    let mut search = BlockSearch {
        attackers: tracked_attackers,
        normal,
        any,
        limit,
        has_any_alone,
        goal: goal.map(u16::from),
        best: None,
        normal_suffix_max,
        any_suffix_max,
    };

    search.search_normal(
        0,
        0,
        0,
        already_blockers_count,
        already_alone,
        &mut counts,
        &mut any_restricted,
        &mut any_chosen_restricted_only,
    );

    search.best.map(|v| u8::try_from(v).unwrap_or(u8::MAX))
}

impl BlockSearch {
    /// Sound upper bound on the maximum requirements achievable from the current partial state.
    #[cold]
    #[inline(never)]
    fn upper_bound(
        &self,
        normal_idx: usize,
        any_idx: usize,
        counts: &[u16],
        any_restricted: &[u16],
    ) -> u16 {
        let mut ub = 0u16;
        for (i, a) in self.attackers.iter().enumerate() {
            ub += a.mb * counts[i];
            if a.minimum > 1 {
                ub += a.mb * any_restricted[i];
            }
            ub += a.mbb;
        }
        ub + self.normal_suffix_max[normal_idx] + self.any_suffix_max[any_idx]
    }

    /// Whether the search has already found a legal completion reaching the goal.
    #[cold]
    #[inline(never)]
    fn hit_goal(&self) -> bool {
        self.goal.is_some_and(|g| self.best.is_some_and(|b| b >= g))
    }

    /// Branch over normal blocker classes, assigning counts of creatures from each class.
    #[cold]
    #[inline(never)]
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn search_normal(
        &mut self,
        class_idx: usize,
        opt_idx: usize,
        left_in_class: u16,
        total_blockers: u16,
        sole_alone: bool,
        counts: &mut [u16],
        any_restricted: &mut [u16],
        any_chosen_restricted_only: &mut Vec<usize>,
    ) {
        if self.hit_goal() {
            return;
        }
        if class_idx == self.normal.len() {
            self.search_any(
                0,
                total_blockers,
                sole_alone,
                counts,
                any_restricted,
                any_chosen_restricted_only,
            );
            return;
        }
        let left = if opt_idx == 0 {
            let ub = self.upper_bound(class_idx, 0, counts, any_restricted);
            if self.best.is_some_and(|b| ub <= b) || self.goal.is_some_and(|g| ub < g) {
                return;
            }
            self.normal[class_idx].count
        } else {
            left_in_class
        };

        let rem_limit = self.limit - total_blockers;
        let tracked_len = self.normal[class_idx].tracked.len();
        let has_plain = self.normal[class_idx].can_block_plain && self.has_any_alone;
        let total_opts = tracked_len + usize::from(has_plain);

        if opt_idx == total_opts || left == 0 || rem_limit == 0 {
            self.search_normal(
                class_idx + 1,
                0,
                0,
                total_blockers,
                sole_alone,
                counts,
                any_restricted,
                any_chosen_restricted_only,
            );
            return;
        }

        let class_alone = self.normal[class_idx].alone;
        if opt_idx < tracked_len {
            let atk = self.normal[class_idx].tracked[opt_idx];
            let a = &self.attackers[atk];
            let max_k = if a.mb > 0 {
                left.min(rem_limit)
            } else {
                // Extra blockers matter only to reach this attacker's minimum or
                // to give a blocker that can't block alone company.
                let need = a.minimum.saturating_sub(counts[atk]);
                let alone_need = if self.has_any_alone {
                    2u16.saturating_sub(total_blockers)
                } else {
                    0
                };
                left.min(rem_limit).min(need.max(alone_need))
            };
            for k in (0..=max_k).rev() {
                counts[atk] += k;
                let new_total = total_blockers + k;
                let new_sole_alone = if new_total == 1 {
                    if total_blockers == 0 {
                        class_alone
                    } else {
                        sole_alone
                    }
                } else {
                    false
                };
                self.search_normal(
                    class_idx,
                    opt_idx + 1,
                    left - k,
                    new_total,
                    new_sole_alone,
                    counts,
                    any_restricted,
                    any_chosen_restricted_only,
                );
                counts[atk] -= k;
                if self.hit_goal() {
                    return;
                }
            }
        } else {
            // Plain attacker option: only useful to raise `total_blockers` to 2.
            let max_k = if total_blockers < 2 {
                left.min(rem_limit).min(2 - total_blockers)
            } else {
                0
            };
            for k in (0..=max_k).rev() {
                let new_total = total_blockers + k;
                let new_sole_alone = if new_total == 1 {
                    if total_blockers == 0 {
                        class_alone
                    } else {
                        sole_alone
                    }
                } else {
                    false
                };
                self.search_normal(
                    class_idx + 1,
                    0,
                    0,
                    new_total,
                    new_sole_alone,
                    counts,
                    any_restricted,
                    any_chosen_restricted_only,
                );
                if self.hit_goal() {
                    return;
                }
            }
        }
    }

    /// Branch over undeclared `can_block_any_number` classes, choosing how many of each class
    /// participate in blocking.
    #[cold]
    #[inline(never)]
    fn search_any(
        &mut self,
        any_idx: usize,
        total_blockers: u16,
        sole_alone: bool,
        counts: &mut [u16],
        any_restricted: &mut [u16],
        any_chosen_restricted_only: &mut Vec<usize>,
    ) {
        if self.hit_goal() {
            return;
        }
        if any_idx == self.any.len() {
            self.evaluate_leaf(
                total_blockers,
                sole_alone,
                counts,
                any_restricted,
                any_chosen_restricted_only,
            );
            return;
        }
        let ub = self.upper_bound(self.normal.len(), any_idx, counts, any_restricted);
        if self.best.is_some_and(|b| ub <= b) || self.goal.is_some_and(|g| ub < g) {
            return;
        }
        let rem_limit = self.limit - total_blockers;
        let max_k = self.any[any_idx].count.min(rem_limit);
        let class_alone = self.any[any_idx].alone;
        let restricted_only =
            self.any[any_idx].unrestricted.is_empty() && !self.any[any_idx].can_block_plain;

        for k in (0..=max_k).rev() {
            if k > 0 {
                for &atk in &self.any[any_idx].unrestricted {
                    counts[atk] += k;
                }
                for &atk in &self.any[any_idx].restricted {
                    any_restricted[atk] += k;
                }
                if restricted_only {
                    any_chosen_restricted_only.push(any_idx);
                }
            }
            let new_total = total_blockers + k;
            let new_sole_alone = if new_total == 1 {
                if total_blockers == 0 {
                    class_alone
                } else {
                    sole_alone
                }
            } else {
                false
            };
            self.search_any(
                any_idx + 1,
                new_total,
                new_sole_alone,
                counts,
                any_restricted,
                any_chosen_restricted_only,
            );
            if k > 0 {
                if restricted_only {
                    any_chosen_restricted_only.pop();
                }
                for &atk in &self.any[any_idx].unrestricted {
                    counts[atk] -= k;
                }
                for &atk in &self.any[any_idx].restricted {
                    any_restricted[atk] -= k;
                }
            }
            if self.hit_goal() {
                return;
            }
        }
    }

    /// Evaluates a complete assignment at a leaf, resolving attackers' minimums for `any_number`
    /// blockers and checking `Alone` and the blocking minimums.
    #[cold]
    #[inline(never)]
    fn evaluate_leaf(
        &mut self,
        total_blockers: u16,
        sole_alone: bool,
        counts: &[u16],
        any_restricted: &[u16],
        any_chosen_restricted_only: &[usize],
    ) {
        if total_blockers == 1 && sole_alone {
            return;
        }
        // Each chosen class that can block only attackers with a minimum must
        // actually block at least one attacker whose minimum can be reached.
        for &any_idx in any_chosen_restricted_only {
            let can_block_any = self.any[any_idx]
                .restricted
                .iter()
                .any(|&atk| counts[atk] + any_restricted[atk] >= self.attackers[atk].minimum);
            if !can_block_any {
                return;
            }
        }
        let mut obeyed = 0u16;
        for (i, a) in self.attackers.iter().enumerate() {
            let possible = counts[i] + any_restricted[i];
            let final_count = if possible >= a.minimum {
                possible
            } else if counts[i] == 0 {
                0
            } else {
                // A declared block can't be taken back to leave the attacker unblocked.
                return;
            };
            obeyed += a.mb * final_count;
            if final_count >= 1 {
                obeyed += a.mbb;
            }
        }
        self.best = Some(self.best.map_or(obeyed, |cur| cur.max(obeyed)));
    }
}
