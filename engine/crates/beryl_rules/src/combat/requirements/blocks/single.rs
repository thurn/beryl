//! Completions when only one attacker has a requirement or a blocking minimum.
//!
//! Implements: none. Counts completions for the blocker requirements solver.

use super::{BlockBoard, TrackedAttacker, can_block_restricted};
use crate::bitboard::Bitboard;
use crate::card::Types;
use crate::continuous::rule_change;
use crate::ids::SlotId;
use crate::layout::Layout;
use crate::state::State;
use crate::table::GameTable;

/// All possible new blocks of the one attacker whose blocker count matters.
pub(super) struct SingleAttacker<S: SlotId> {
    slot: S,
    rule: TrackedAttacker,
    declared: Bitboard<S>,
    available: Bitboard<S>,
    multiple: Bitboard<S>,
    limit: u32,
    declared_count: u32,
    available_count: u32,
    free_count: u32,
}

impl<S: SlotId> SingleAttacker<S> {
    #[cold]
    #[inline(never)]
    pub(super) fn of<L: Layout<Slot = S>>(
        board: &BlockBoard<L>,
        s: &State<L>,
        t: &GameTable,
    ) -> Option<Self> {
        let &[(slot, rule)] = board.tracked.as_slice() else {
            return None;
        };
        if board.has_alone_rule {
            return None;
        }
        let defending = s.defending_players();
        let multiple_possible = rule_change::multiple_blocks_possible(t);
        let mut available = Bitboard::EMPTY;
        let mut multiple = Bitboard::EMPTY;
        for (blocker, derived) in s.permanents_with_derived() {
            let o = s.object(blocker);
            if o.is_tapped()
                || (!o.is_blocking()
                    && (!defending.contains(derived.controller)
                        || !derived.types.contains(Types::CREATURE)))
                || o.blocks(slot)
                || rule_change::cant_block(s, t, blocker)
            {
                continue;
            }
            let can_block_more =
                multiple_possible && rule_change::can_block_any_number(s, t, blocker);
            if (!o.is_blocking() || can_block_more) && can_block_restricted(s, t, blocker, slot) {
                if !o.is_blocking() {
                    available.insert(blocker);
                }
                if can_block_more {
                    multiple.insert(blocker);
                }
            }
        }
        let declared = board.declared;
        Some(Self {
            slot,
            rule,
            declared,
            available,
            multiple,
            limit: u32::from(board.limit),
            declared_count: declared.count(),
            available_count: available.count(),
            free_count: (declared & multiple).count(),
        })
    }

    /// Under [CR 509.1c], an assignment that obeys fewer than "the maximum possible number of
    /// requirements that could be obeyed without disobeying any restrictions" is illegal.
    /// With one tracked attacker, every other block can be left out unless it is the proposed
    /// pick. Add as many blocks of that attacker as the limit allows. A blocker that can block
    /// again uses no additional place.
    ///
    /// [CR 509.1c]: https://yawgatog.com/resources/magic-rules/#R5091c
    #[cold]
    #[inline(never)]
    pub(super) fn best(&self, extra: Option<(S, S)>) -> Option<u8> {
        let mut declared = self.declared_count;
        let mut available = self.available_count;
        let mut free = self.free_count;
        let mut forced = u32::from(self.rule.already);
        if let Some((blocker, attacker)) = extra {
            if !self.declared.contains(blocker) {
                declared += 1;
                if self.available.contains(blocker) {
                    available -= 1;
                    free += u32::from(self.multiple.contains(blocker));
                }
            }
            if attacker == self.slot {
                forced += 1;
                free -= u32::from(self.multiple.contains(blocker));
            }
        }
        let remaining = self.limit.checked_sub(declared)?;
        let possible = forced + free + available.min(remaining);
        if possible < u32::from(self.rule.minimum) {
            return (forced == 0).then_some(0);
        }
        let score = u32::from(self.rule.mb) * possible + u32::from(self.rule.mbb);
        Some(u8::try_from(score).unwrap_or(u8::MAX))
    }
}
