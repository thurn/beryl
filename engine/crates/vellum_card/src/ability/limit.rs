//! How often an activated ability may be activated, beyond its timing: once each turn, and the
//! keywords boast, exhaust and power-up.

use super::{Ability, AbilityKind};

/// How often an activated ability may be activated, beyond its timing. The restriction
/// stays with the object if its controller changes ([CR 602.5b]): "If an activated ability
/// has a restriction on its use (for example, 'Activate only once each turn'), the restriction
/// continues to apply to that object even if its controller changes."
///
/// [CR 602.5b]: https://yawgatog.com/resources/magic-rules/#R6025b
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Limit {
    None,
    /// "Activate only once each turn." (CR 602.5b), or of a triggered ability "This ability
    /// triggers only once each turn." ([`Ability::triggers_once_each_turn`]).
    OnceEachTurn,
    /// Boast ([`Ability::boast`]): once each turn, and only if this creature attacked this turn.
    Boast,
    /// Exhaust ([`Ability::exhaust`]): only once for this object.
    Exhaust,
    /// Power-up ([`Ability::power_up`]): only once for this object, and it costs less the turn
    /// the object entered.
    PowerUp,
}

impl Limit {
    /// The name of the variant of a limit written as a keyword before the ability's cost, as
    /// "Boast — {1}:": `Boast`, `Exhaust` or `PowerUp`. `None` for the others.
    pub const fn keyword_name(self) -> Option<&'static str> {
        match self {
            Limit::Boast => Some("Boast"),
            Limit::Exhaust => Some("Exhaust"),
            Limit::PowerUp => Some("PowerUp"),
            Limit::None | Limit::OnceEachTurn => None,
        }
    }

    /// Whether the limit is once for the object's life rather than once each turn.
    #[inline]
    pub const fn is_once(self) -> bool {
        matches!(self, Limit::Exhaust | Limit::PowerUp)
    }
}

/// The builders and readers of an activation limit.
impl Ability {
    /// “Activate only once each turn.” The restriction belongs to this ability of this
    /// permanent, including if the permanent changes controllers.
    #[must_use]
    pub const fn once_each_turn(self) -> Ability {
        assert!(matches!(self.kind, AbilityKind::Activated));
        self.limited(Limit::OnceEachTurn)
    }

    /// "This ability triggers only once each turn.", said after a triggered ability's effect:
    /// once it has triggered in a turn, it doesn't trigger again that turn. No rule defines
    /// the sentence; speed's inherent ability uses it ([CR 702.179d]): "That ability is
    /// 'Whenever one or more opponents lose life during your turn, if your speed is less than
    /// 4, your speed increases by 1. This ability triggers only once each turn.'" As with an
    /// activated ability's limit, it belongs to this ability of this permanent. Blood
    /// Hustler's, Academy Wall's and Enduring Innocence's.
    ///
    /// [CR 702.179d]: https://yawgatog.com/resources/magic-rules/#R702179d
    #[must_use]
    pub const fn triggers_once_each_turn(self) -> Ability {
        assert!(matches!(self.kind, AbilityKind::Triggered));
        self.limited(Limit::OnceEachTurn)
    }

    /// Boast ([CR 702.142a]): "'Boast — [Cost]: [Effect]' means '[Cost]: [Effect]. Activate
    /// only if this creature attacked this turn and only once each turn.'" As Duskwielder's
    /// and Axgard Braggart's. Only a creature declared as an attacker attacked, so one put onto
    /// the battlefield attacking cannot boast that turn (see CR 508.4), and an additional
    /// combat does not allow a second boast. A player who gains control of a creature after it
    /// attacked may boast with it if nobody has that turn (see CR 602.5b).
    ///
    /// [CR 702.142a]: https://yawgatog.com/resources/magic-rules/#R702142a
    #[must_use]
    pub const fn boast(self) -> Ability {
        assert!(
            matches!(self.kind, AbilityKind::Activated),
            "only an activated ability boasts"
        );
        self.limited(Limit::Boast)
    }

    /// Exhaust ([CR 702.177a]): "'Exhaust — [Cost]: [Effect]' means '[Cost]: [Effect].
    /// Activate only once.'" As Loot, the Pathfinder's, whose first is a mana ability, and
    /// Camera Launcher's. A permanent that leaves the battlefield and returns is a new object,
    /// which may activate it again (see CR 400.7). The mana solver spends an exhaust mana
    /// ability only where no payment without it exists.
    ///
    /// [CR 702.177a]: https://yawgatog.com/resources/magic-rules/#R702177a
    #[must_use]
    pub const fn exhaust(self) -> Ability {
        assert!(
            matches!(self.kind, AbilityKind::Activated | AbilityKind::Mana),
            "only an activated or mana ability is an exhaust ability"
        );
        self.limited(Limit::Exhaust)
    }

    /// Power-up ([CR 702.193a]): "'Power-up — [Cost]: [Effect]' means '[Cost]: [Effect]. If
    /// this permanent entered this turn, this ability's cost is reduced by this permanent's
    /// mana cost. Activate this ability only once.'" As Volcanic Villain's and Aerial
    /// Doombot's.
    ///
    /// [CR 702.193a]: https://yawgatog.com/resources/magic-rules/#R702193a
    #[must_use]
    pub const fn power_up(self) -> Ability {
        assert!(
            matches!(self.kind, AbilityKind::Activated),
            "only an activated ability is a power-up ability"
        );
        self.limited(Limit::PowerUp)
    }

    const fn limited(self, limit: Limit) -> Ability {
        assert!(
            matches!(self.limit, Limit::None),
            "an ability has one activation limit"
        );
        Ability { limit, ..self }
    }

    /// Whether this activated ability can be activated only once each turn, or this triggered
    /// ability triggers only once each turn.
    pub const fn is_once_each_turn(&self) -> bool {
        matches!(self.limit, Limit::OnceEachTurn)
    }

    /// How often it may be activated ([`Limit`]).
    #[inline]
    pub const fn limit(&self) -> Limit {
        self.limit
    }
}
