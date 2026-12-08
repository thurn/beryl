//! The monarch, the initiative, and the city’s blessing.

/// A designation a player can have. The monarch and initiative each have an exclusive
/// holder and provide sourceless triggered abilities controlled by that holder.
///
/// [CR 726.1](https://yawgatog.com/resources/magic-rules/#R7261): "The monarch is a
/// designation a player can have. There is no monarch in a game until an effect instructs a
/// player to become the monarch."
///
/// [CR 727.1](https://yawgatog.com/resources/magic-rules/#R7271): "The initiative is a
/// designation a player can have. There is no initiative in a game until an effect instructs
/// a player to take the initiative."
///
/// A player takes a designation from whoever holds it
/// ([CR 726.3](https://yawgatog.com/resources/magic-rules/#R7263)): "As a player becomes the
/// monarch, the current monarch ceases to be the monarch." A player who already holds it can
/// take it again, which triggers what waits for a player to take it
/// ([CR 727.5](https://yawgatog.com/resources/magic-rules/#R7275)): "this causes the last
/// triggered ability in 727.2 to trigger but does not create a second initiative
/// designation."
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
    /// [CR 702.131c](https://yawgatog.com/resources/magic-rules/#R702131c):
    /// "Any number of players may have the city’s blessing at the same time."
    CitysBlessing,
}

impl PlayerDesignation {
    /// Every designation, in the order of their indices.
    pub const ALL: [PlayerDesignation; 3] = [
        PlayerDesignation::Monarch,
        PlayerDesignation::Initiative,
        PlayerDesignation::CitysBlessing,
    ];

    /// Whether taking this designation takes it away from its previous holder.
    pub const fn is_exclusive(self) -> bool {
        matches!(self, Self::Monarch | Self::Initiative)
    }

    /// Its place in [`PlayerDesignation::ALL`].
    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }
}
