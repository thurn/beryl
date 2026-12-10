//! Why the rules cannot check a rule change a card names.
//!
//! Implements: none. Names the reasons a card table refuses a rule change.

#[cfg(doc)]
use super::{RuleKind, Rules};

/// Why the rules cannot check a rule change: the part of it no code reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unchecked {
    /// It governs what no check reads: the loyalty abilities of permanents other than the
    /// one with the ability, or their timing as the rules have it already; casting that no
    /// one can do; blocking or attacking with creatures other than the one with the ability,
    /// or when rather than whether one blocks or attacks; what a spell costs together with
    /// when it is cast; a combat requirement or restriction about creatures the check does
    /// not find it on ([`RuleKind::of`] lists those it does); or an effect starts one that
    /// is asked of a permanent and is no combat requirement or restriction.
    Rule,
    /// It governs casting the spells a filter accepts, and the filter asks for more than a
    /// spell's own characteristics.
    Filter,
    /// It is read for players other than "you", "each opponent" and "each player", or, of
    /// a permanent's own loyalty abilities, for any but "you".
    Players,
    /// A static ability changes a rule for players on a condition the layers cannot read.
    /// Or two abilities make the same rule change for their permanents on different conditions.
    Condition,
    /// The game's cards name more rule changes than a set of them holds
    /// ([`Rules::CAPACITY`]).
    Rules,
}
