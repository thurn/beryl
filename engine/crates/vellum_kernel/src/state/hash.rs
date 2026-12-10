//! How a game's state hashes: every field in game order, with what most games leave empty
//! hashed only while it holds something, so a game that does not use it keeps its pinned hash.
//!
//! Implements: none. Hashing serves search and the benchmarks' pinned positions, not a rule.

use vellum_card::TurnStep;

use crate::layout::{Layout, Queue, Table};
use crate::state::State;
use crate::subgame::CompletedTurns;

/// Hashes every field in game order (excluding store-key caches) so field reordering keeps
/// pinned benchmark hashes intact.
impl<L: Layout> std::hash::Hash for State<L> {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.hash_position(h, true);
        // Hashed with a tag only when present so ordinary games keep their pinned hash.
        if self.restarted_turns != 0 {
            (0u8, self.restarted_turns).hash(h);
        }
        let subgame_turns = self.subgame_turns.get();
        if subgame_turns != 0 {
            (1u8, subgame_turns).hash(h);
        }
        if let Some(outer) = self.suspended_game() {
            2u8.hash(h);
            outer.hash(h);
        }
    }
}

impl<L: Layout> State<L> {
    /// Hashes this game's position, with the budgets or without them ([`State::canonical_hash`]).
    pub(crate) fn hash_position<H: std::hash::Hasher>(&self, h: &mut H, with_budgets: bool) {
        use std::hash::Hash;
        let State {
            turn,
            players,
            budgets,
            listening,
            replacing,
            // Found from the faces on the battlefield, which the hash covers.
            layer_inputs: _,
            outcome,
            profile,
            flags,
            static_rules,
            battlefield,
            rng,
            knowledge,
            keyed: _,
            // Each phased-out permanent's flags say it, and the objects are hashed.
            phased_out: _,
            zones,
            pending,
            objects,
            derived,
            stack,
            stack_damage,
            captured_words,
            triggers,
            delayed,
            carried_objects,
            last_known,
            departed_spells,
            effects,
            memos,
            trackers,
            counters,
            player_counters,
            player_marks,
            // Found from the faces on the battlefield and the memos, which the hash covers.
            elsewhere: _,
            grants,
            // Bookkeeping about the past that only the loop check reads ([`crate::repeats`]).
            repeats: _,
            // Bookkeeping about the past, which changes no state trigger's condition.
            states_due: _,
            // Admitted cards stay in the game; a revealed companion is hashed below.
            sideboard_taken,
            turn_plan,
            outer: _,
            subgame_turns: _,
            restarted_turns: _,
            // Each stacked object hashes its multiplicity when > 1.
            stacked: _,
            seating,
            command,
        } = self;
        crate::seating::hash_slots::<L, _>(self.seated(), objects.as_slice(), h);
        battlefield.hash(h);
        crate::seating::hash_positions::<L, _>(self.seated(), derived.as_slice(), h);
        // Empty in a game where nothing grants an ability, which hashes as it did before the
        // table. The masks of the layer results name its rows, so it is hashed with them.
        if !grants.rows.is_empty() {
            grants.rows.hash(h);
        }
        listening.hash(h);
        replacing.hash(h);
        static_rules.hash(h);
        zones.hash(h);
        players.hash(h);
        turn.hash(h);
        stack.hash(h);
        if !stack_damage.is_empty() {
            stack_damage.hash(h);
        }
        // Empty in a game without a text change, which hashes as it did before the table.
        if !captured_words.is_empty() {
            captured_words.hash(h);
        }
        triggers.hash(h);
        delayed.hash(h);
        if !carried_objects.is_empty() {
            carried_objects.hash(h);
        }
        last_known.hash(h);
        // Empty in a game whose cards copy no spell of their own, which hashes as it did
        // before the table.
        if !departed_spells.is_empty() {
            departed_spells.hash(h);
        }
        effects.hash(h);
        memos.hash(h);
        trackers.hash(h);
        counters.hash(h);
        if !player_counters.is_empty() {
            player_counters.hash(h);
        }
        // A tuple hashes its members in order: the command zone hashes after the marks.
        (player_marks, command).hash(h);
        pending.hash(h);
        knowledge.hash(h);
        rng.hash(h);
        profile.hash(h);
        if with_budgets {
            budgets.hash(h);
        }
        flags.hash(h);
        outcome.hash(h);
        if !turn_plan.is_unused() && (self.has_turn_plan() || turn.step() == TurnStep::Cleanup) {
            turn_plan.hash(h);
        }
        // None in a game where no player revealed a companion, which hashes as it did before.
        if sideboard_taken.has_companion() {
            sideboard_taken.companions().hash(h);
        }
        // Nothing in Small, nor in a game of two in Large where nobody has left.
        seating.hash(h);
    }
}
