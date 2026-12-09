//! Casting permissions in the Effects store.
//!
//! Implements: none. Records which card each player may cast and on what terms.

use vellum_card::{FaceIx, PermitStatus};

use crate::ids::Seat;
use crate::layout::{Layout, Small};
use crate::object::ObjectRef;
use crate::store::Duration;

#[cfg(doc)]
use super::Continuous;
use super::MoveReplacement;

/// A permission to cast the affected card from the zone it is in, with the terms a spell
/// cast under it is cast on
/// (see [CR 601.3](https://yawgatog.com/resources/magic-rules/#R6013)): "A player can begin to
/// cast a spell only if a rule or effect allows that player to cast it". It is an entry on
/// one incarnation of the card, so it ends when the card leaves that zone
/// (see [CR 400.7](https://yawgatog.com/resources/magic-rules/#R4007)), whatever its duration.
///
/// The terms are about the spell, which is a new object: as it is cast the rules start
/// them on it, a [`Continuous::Cost`] for the increase and a [`Continuous::Move`] for the
/// replacement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Permission {
    /// Who may cast the card, which need not be its owner.
    pub player: Seat,
    /// Generic mana the spell costs more, as in "A spell cast this way costs {2} more to
    /// cast."
    pub increase: u8,
    /// The permission from resolving an Adventure only allows the card's normal face
    /// (see [CR 716.3d]): "It can’t be cast as an Adventure this way".
    ///
    /// [CR 716.3d]: https://yawgatog.com/resources/magic-rules/#R7163d
    pub on_adventure: bool,
    /// Where the spell goes instead as it leaves the stack: "If that spell would be put
    /// into your graveyard, exile it instead.", or flashback's own.
    pub replacement: Option<MoveReplacement>,
    /// The turn during which this permission was granted, if it applies only on later turns.
    pub unavailable_on_turn: Option<u16>,
    /// The spell is cast without paying its mana cost, an alternative cost
    /// (see [CR 118.9](https://yawgatog.com/resources/magic-rules/#R1189)): "Alternative costs
    /// are usually phrased, ... 'You may cast [this object] without paying its mana cost.'"
    pub free: bool,
    /// A land card may be played under it as well as a spell cast
    /// (see [CR 116.2a](https://yawgatog.com/resources/magic-rules/#R1162a)): "To play a land, a
    /// player puts that land onto the battlefield from the zone it was in (usually that
    /// player's hand)."
    pub plays_land: bool,
    /// Whether the card is plotted or foretold while the permission lasts.
    pub status: PermitStatus,
}

// A permission that opens immediately, costs its mana cost, plays no land and makes the card
// neither plotted nor foretold hashes as it did before permissions kept those.
impl std::hash::Hash for Permission {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.player.hash(h);
        self.increase.hash(h);
        self.on_adventure.hash(h);
        self.replacement.hash(h);
        if let Some(turn) = self.unavailable_on_turn {
            turn.hash(h);
        }
        if self.free || self.plays_land {
            (self.free, self.plays_land).hash(h);
        }
        if self.status != PermitStatus::None {
            self.status.hash(h);
        }
    }
}

impl Permission {
    /// A permission for `player` to cast the card on no terms but the card's own.
    #[must_use]
    pub const fn new(player: Seat) -> Permission {
        Permission {
            player,
            increase: 0,
            on_adventure: false,
            replacement: None,
            unavailable_on_turn: None,
            free: false,
            plays_land: false,
            status: PermitStatus::None,
        }
    }

    /// Whether this permission's casting window has opened.
    #[inline]
    pub fn available_on(self, turn: u16) -> bool {
        self.unavailable_on_turn != Some(turn)
    }

    /// Whether this permission lets its player begin to cast the card now: its window has
    /// opened ([`Permission::available_on`]), and a plotted card's only at sorcery speed, which
    /// `as_sorcery` says (see [CR 702.170d]): "A plotted card's owner may cast it from exile
    /// without paying its mana cost during their main phase while the stack is empty during
    /// any turn after the turn in which it became plotted."
    ///
    /// [CR 702.170d]: https://yawgatog.com/resources/magic-rules/#R702170d
    #[inline]
    pub fn available(self, turn: u16, as_sorcery: impl FnOnce() -> bool) -> bool {
        self.available_on(turn) && (self.status != PermitStatus::Plotted || as_sorcery())
    }

    /// Whether this permission authorizes casting `face`.
    #[inline]
    pub fn allows_face(self, face: FaceIx) -> bool {
        !self.on_adventure || face != FaceIx::BACK
    }

    /// Whether the card has flashback by it, its flashback cost the card's mana cost
    /// (see [CR 702.34a](https://yawgatog.com/resources/magic-rules/#R70234a)): "'Flashback
    /// [cost]' means 'You may cast this card from your graveyard if the resulting spell is an
    /// instant or sorcery spell by paying [cost] rather than paying its mana cost'". Paying it
    /// is an alternative cost, so no other can be chosen with it.
    #[inline]
    pub fn is_flashback(self) -> bool {
        self.replacement == Some(MoveReplacement::Flashback)
    }
}

/// A casting permission's card, its terms, its duration, and the card whose spell or ability
/// granted it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Permitted<L: Layout = Small> {
    pub card: ObjectRef<L>,
    pub terms: Permission,
    pub duration: Duration,
    pub source: L::Card,
}
