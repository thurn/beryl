//! [`PlayerRules`]: what a static ability or effect changes about the players themselves, as
//! "Your life total can't change" or "You have hexproof".

use crate::characteristics::Colors;

#[cfg(doc)]
use super::Governed;

/// What a [`Governed::Player`] changes about the players it applies to, one bit for each.
///
/// Bits 0 to 11 are the constants below (bits 5 to 9 the colors of hexproof). Bits 12 to 15
/// are free.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PlayerRules(u16);

impl PlayerRules {
    /// "Your life total can't change": the players can't gain life ([CR 119.7]) and can't lose
    /// life ([CR 119.8]): "If an effect says that a player can't lose life, that player can't
    /// make an exchange such that the player's life total would become lower ... In addition, a
    /// cost that involves having that player pay life can't be paid." Damage is still dealt to
    /// them.
    ///
    /// [CR 119.7]: https://yawgatog.com/resources/magic-rules/#R1197
    /// [CR 119.8]: https://yawgatog.com/resources/magic-rules/#R1198
    pub const LIFE_CANT_CHANGE: PlayerRules = PlayerRules(1 << 0);
    /// "You gain protection from everything" ([CR 702.16j]): "A permanent or player with
    /// protection from everything has protection from each object regardless of that object's
    /// characteristic values. Such a permanent or player can't be targeted by spells or
    /// abilities and can't be enchanted by Auras. ... All damage that would be dealt to such a
    /// permanent or player is prevented."
    ///
    /// [CR 702.16j]: https://yawgatog.com/resources/magic-rules/#R70216j
    pub const PROTECTION_FROM_EVERYTHING: PlayerRules = PlayerRules(1 << 1);

    /// "You have no maximum hand size" (see CR 514.1).
    pub const NO_MAXIMUM_HAND_SIZE: PlayerRules = PlayerRules(1 << 2);

    /// "Can't draw more than one card each turn", as "Each opponent can't draw more than one
    /// card each turn." says: once a player has drawn a card this turn, each further draw of
    /// theirs can't happen. The cards counted include those drawn before the change began, and
    /// a replaced draw drew no card, so it is not counted. A draw that can't happen can't be
    /// replaced either (see CR 614.17c).
    pub const ONE_DRAW_EACH_TURN: PlayerRules = PlayerRules(1 << 3);

    /// "You have hexproof" (CR 702.11c).
    pub const HEXPROOF: PlayerRules = PlayerRules(1 << 4);
    pub const HEXPROOF_FROM_WHITE: PlayerRules = Self::hexproof_from(Colors::WHITE);
    pub const HEXPROOF_FROM_BLUE: PlayerRules = Self::hexproof_from(Colors::BLUE);
    pub const HEXPROOF_FROM_BLACK: PlayerRules = Self::hexproof_from(Colors::BLACK);
    pub const HEXPROOF_FROM_RED: PlayerRules = Self::hexproof_from(Colors::RED);
    pub const HEXPROOF_FROM_GREEN: PlayerRules = Self::hexproof_from(Colors::GREEN);

    /// "Can't gain life" ([CR 119.7]): "If an effect says that a player can't gain life, that
    /// player can't make an exchange such that the player's life total would become higher ...
    /// In addition, a cost that involves having that player gain life can't be paid, and a
    /// replacement effect that would replace a life gain event affecting that player won't do
    /// anything." Spells and abilities that would have the player gain life still resolve,
    /// without the gain. A static ability says it of players while its source is on the
    /// battlefield (Rampaging Ferocidon's "Players can't gain life."), and a resolving effect
    /// for a turn or for the rest of the game (Stigma Lasher, Screaming Nemesis).
    ///
    /// [CR 119.7]: https://yawgatog.com/resources/magic-rules/#R1197
    pub const CANT_GAIN_LIFE: PlayerRules = PlayerRules(1 << 10);

    /// "You may look at the top card of your library any time" ([CR 401.5]): "Some effects ...
    /// say that a player may look at the top card of their library. If the top card of the
    /// player's library changes while a spell is being cast, the new top card won't be revealed
    /// and can't be looked at until the spell becomes cast". As Augur of Autumn, Mystic Forge,
    /// Bolas's Citadel and Courser of Kruphix say it.
    ///
    /// [CR 401.5]: https://yawgatog.com/resources/magic-rules/#R4015
    pub const LOOK_AT_TOP_OF_LIBRARY: PlayerRules = PlayerRules(1 << 11);

    /// "You have hexproof from [color]" for each supplied color.
    pub const fn hexproof_from(colors: Colors) -> PlayerRules {
        PlayerRules(((colors.0 & 0x1f) as u16) << 5)
    }

    /// The colors these rules give a player hexproof from.
    pub const fn hexproof_colors(self) -> Colors {
        Colors(((self.0 >> 5) & 0x1f) as u8)
    }

    /// Both sets' changes.
    #[must_use]
    pub const fn union(self, other: PlayerRules) -> PlayerRules {
        PlayerRules(self.0 | other.0)
    }

    /// Whether it makes any change `other` makes.
    pub const fn intersects(self, other: PlayerRules) -> bool {
        self.0 & other.0 != 0
    }

    /// The bits of its changes.
    pub const fn bits(self) -> u16 {
        self.0
    }

    /// Whether it makes every change `other` makes.
    pub const fn contains(self, other: PlayerRules) -> bool {
        self.0 & other.0 == other.0
    }
}
