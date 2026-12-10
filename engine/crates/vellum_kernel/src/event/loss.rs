//! Why a player lost the game, as the event of the loss says.
//!
//! Implements: none. Defines the record of a loss's cause.

use vellum_card::{FaceAbility, FaceIx};

use crate::layout::{Layout, Small};
use crate::object::ObjectRef;

/// Why a player lost the game (see [CR 104.3]): "There are several ways to lose the game."
///
/// [CR 104.3]: https://yawgatog.com/resources/magic-rules/#R1043
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LossCause<L: Layout = Small> {
    /// See [CR 704.5a](https://yawgatog.com/resources/magic-rules/#R7045a): "If a player has 0 or less
    /// life, that player loses the game." What lowered it is in the events before.
    Life,
    /// See [CR 704.5b](https://yawgatog.com/resources/magic-rules/#R7045b): "If a player attempted to
    /// draw a card from a library with no cards in it since the last time state-based actions were
    /// checked, that player loses the game."
    Library,
    /// An effect had their opponent win (see [CR 104.2b]: "An effect may state that a player wins the
    /// game") or had them lose (see [CR 104.3e]: "An effect may state that a player loses the game"):
    /// the ability of `face` of `card` that did, or its spell when `ability` is none, and the
    /// object that had it, if any.
    ///
    /// [CR 104.2b]: https://yawgatog.com/resources/magic-rules/#R1042b
    /// [CR 104.3e]: https://yawgatog.com/resources/magic-rules/#R1043e
    Effect {
        source: Option<ObjectRef<L>>,
        card: L::Card,
        face: FaceIx,
        ability: Option<FaceAbility>,
    },
    /// See [CR 104.3a](https://yawgatog.com/resources/magic-rules/#R1043a): "A player can concede the
    /// game at any time. A player who concedes leaves the game immediately. That player loses the
    /// game."
    Concede,
    /// See [CR 704.5c]: "If a player has ten or more poison counters, that player loses the
    /// game. Ignore this rule in Two-Headed Giant games; see rule 704.6b instead."
    ///
    /// [CR 704.5c]: https://yawgatog.com/resources/magic-rules/#R7045c
    Poison,
    /// See [CR 704.6c]: "In a Commander game, a player who's been dealt 21 or more combat
    /// damage by the same commander over the course of the game loses the game."
    ///
    /// [CR 704.6c]: https://yawgatog.com/resources/magic-rules/#R7046c
    CommanderDamage,
}
