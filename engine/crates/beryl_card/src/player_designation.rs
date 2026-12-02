//! The designations a player can have that carry rules of their own: the monarch and the
//! initiative.

/// A designation a player can have, which one player at a time holds and which brings
/// triggered abilities with no source, controlled by its holder.
///
/// [CR 726.1](https://yawgatog.com/resources/magic-rules/#R7261): "The monarch is a
/// designation a player can have. There is no monarch in a game until an effect instructs a
/// player to become the monarch."
///
/// [CR 727.1](https://yawgatog.com/resources/magic-rules/#R7271): "The initiative is a
/// designation a player can have. There is no initiative in a game until an effect instructs
/// a player to take the initiative."
///
/// Its abilities are those of a card definition that no deck holds, whose shape is
/// [`crate::Shape::Designation`] of it: a card that can give the designation lists that
/// definition among what it creates ([`crate::CardDef::creating`]), as a card lists its
/// emblem.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlayerDesignation {
    /// "The monarch" (CR 726).
    Monarch,
    /// "The initiative" (CR 727).
    Initiative,
}

impl PlayerDesignation {
    /// Every designation, in the order of their indices.
    pub const ALL: [PlayerDesignation; 2] =
        [PlayerDesignation::Monarch, PlayerDesignation::Initiative];

    /// Its place in [`PlayerDesignation::ALL`].
    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }
}
