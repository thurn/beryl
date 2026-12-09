//! Keyword abilities that are special actions taken from the hand, which don't use the stack
//! ([CR 116.2](https://yawgatog.com/resources/magic-rules/#R1162)): "There are twelve special
//! actions". Plot, foretell and suspend each exile their card from its owner's hand, plotted,
//! face down or with time counters.
//!
//! Each is an activated ability with [`OfKind::SpecialAction`] that works in the hand, so the
//! scan that offers cycling offers it. Once its cost is paid its effect happens at once and
//! its player keeps priority.

use crate::Ability;
use crate::continuous::Duration;
use crate::cost::Cost;
use crate::effect::build::{exile, permit_cast, sequence};
use crate::effect::{CastTerms, Effect, KeywordEffect, Objects, Players};
use crate::ids::{Zone, ZoneSet};
use crate::mana::{ManaCost, mana};

use super::super::{Behavior, OfKind};

/// What plotting does: the card is exiled, and while it stays there its owner may cast it on a
/// later turn as a plotted card ([`CastTerms::PLOTTED`]).
static PLOT_EFFECT: Effect = sequence(&[
    exile(Objects::This),
    permit_cast(
        Players::You,
        Objects::Those,
        Duration::Indefinite,
        CastTerms::PLOTTED,
    ),
]);

/// What foretelling does: the card is exiled face down, and while it stays there its owner may
/// cast it on a later turn for its foretell cost ([`CastTerms::FORETOLD`]).
static FORETELL_EFFECT: Effect = sequence(&[
    Effect::Keyword(&KeywordEffect::ExileFaceDown(Objects::This)),
    permit_cast(
        Players::You,
        Objects::Those,
        Duration::Indefinite,
        CastTerms::FORETOLD,
    ),
]);

/// What foretelling costs ([CR 116.2h]): "A player who has a card with foretell in their hand
/// may pay {2} and exile that card face down."
///
/// [CR 116.2h]: https://yawgatog.com/resources/magic-rules/#R1162h
const FORETELL_COST: ManaCost = mana("{2}");

impl Ability {
    /// "Plot [cost]" ([CR 702.170a]): "Any time you have priority during your main phase while
    /// the stack is empty, you may exile this card from your hand and pay [cost]. It becomes a
    /// plotted card." Highway Robbery, Stingerback Terror, Fblthp, Lostest Mascot.
    ///
    /// [CR 702.170a]: https://yawgatog.com/resources/magic-rules/#R702170a
    pub const fn plot(cost: ManaCost) -> Ability {
        Self::special_action(Cost::mana(cost), &PLOT_EFFECT).as_a_sorcery()
    }

    /// Foretell's special action ([CR 702.143a]): "Foretell is a keyword that functions while
    /// the card with foretell is in a player's hand. Any time a player has priority during their
    /// turn, that player may pay {2} and exile a card with foretell from their hand face down."
    /// The face also lists [`crate::CastingOption::Foretell`], the cost the foretold card is
    /// cast for. Saw It Coming, Doomskar, Behold the Multitude.
    ///
    /// [CR 702.143a]: https://yawgatog.com/resources/magic-rules/#R702143a
    pub const fn foretell() -> Ability {
        Self::special_action(Cost::mana(FORETELL_COST), &FORETELL_EFFECT).during_your_turn()
    }

    const fn special_action(cost: Cost, effect: &'static Effect) -> Ability {
        Ability {
            of_kind: OfKind::SpecialAction,
            ..Ability::activated(cost)
                .in_zones(ZoneSet::of(Zone::Hand))
                .effect(effect)
        }
    }

    /// Whether this ability is a special action from the hand: plot, foretell or suspend
    /// ([`OfKind::SpecialAction`]).
    pub const fn is_special_action(&self) -> bool {
        matches!(self.of_kind, OfKind::SpecialAction)
    }

    /// Whether this ability is foretell's special action ([`Ability::foretell`]), which the
    /// face's [`crate::CastingOption::Foretell`] line says.
    pub fn is_foretell(&self) -> bool {
        self.is_special_action()
            && matches!(self.body(), Behavior::Data(effect) if std::ptr::eq(effect, &raw const FORETELL_EFFECT))
    }

    /// Whether this ability is plot's special action ([`Ability::plot`]).
    pub fn is_plot(&self) -> bool {
        self.is_special_action()
            && matches!(self.body(), Behavior::Data(effect) if std::ptr::eq(effect, &raw const PLOT_EFFECT))
    }
}
