//! Keyword abilities that work from the hand to change how a spell is cast: madness, which
//! exiles a discarded card so that it can be cast for its madness cost, and splice, which
//! reveals a card as another spell is cast to add its text to that spell.
//!
//! Madness is two abilities ([CR 702.35a]): a replacement of the card's discard that works in
//! the hand ([`Ability::madness`]), and a triggered ability that the face's
//! [`crate::CastingOption::Madness`] supplies ([`MADNESS_CAST`]). The face lists both, and the
//! renderer says the pair as the option's keyword line. Splice is one static ability that works
//! in the hand ([`Ability::splice_onto`]); the text a spliced card adds is its own spell
//! ability, so it needs no other data.
//!
//! [CR 702.35a]: https://yawgatog.com/resources/magic-rules/#R70235a

use crate::cost::Cost;
use crate::effect::build::{if_then, put_into_graveyard, sequence};
use crate::effect::{CastFace, Condition, Effect, Objects, Players};
use crate::filter::Filter;
use crate::ids::{Zone, ZoneSet};
use crate::mana::ManaCost;
use crate::trigger::{Subject, Trigger, TriggerEvent};
use crate::{Ability, AbilityKind, Replaced, Replacement, Rewrite};

use super::super::OfKind;

/// Madness's first ability as a replacement ([CR 702.35a]): "If a player would discard this
/// card, that player discards it, but exiles it instead of putting it into their graveyard".
///
/// [CR 702.35a]: https://yawgatog.com/resources/magic-rules/#R70235a
static MADNESS_DISCARD: Replacement = Replacement {
    replaces: Replaced::Discarded,
    rewrite: Rewrite::Madness,
};

/// Madness's cast ([CR 702.35a]): "its owner may cast it by paying [cost] rather than paying
/// its mana cost. If that player doesn't, they put this card into their graveyard." The cast
/// offered is only for the madness cost, as the rules read from the resolving ability.
///
/// [CR 702.35a]: https://yawgatog.com/resources/magic-rules/#R70235a
static MADNESS_CAST_EFFECT: Effect = sequence(&[
    Effect::MayCast {
        player: Players::OwnerOf(Objects::This),
        card: Objects::This,
        free: false,
        free_below: None,
        copy: false,
        face: CastFace::Up,
        within_x: false,
    },
    if_then(
        Condition::Not(&Condition::Did),
        &put_into_graveyard(Objects::This),
    ),
]);

/// "When this card is exiled this way": the madness trigger is queued by the discard it
/// replaces, never matched against an event, so its trigger only names the card.
const EXILED_THIS_WAY: Trigger = Trigger::of(TriggerEvent::Discards, Subject::This);

/// Madness's second ability ([CR 702.35a]): "When this card is exiled this way, its owner may
/// cast it by paying [cost] rather than paying its mana cost. If that player doesn't, they put
/// this card into their graveyard." It works in exile. [`crate::CastingOption::Madness`]
/// supplies it ([`crate::OptionTrigger::Exiled`]), so a face lists only the option.
///
/// [CR 702.35a]: https://yawgatog.com/resources/magic-rules/#R70235a
pub static MADNESS_CAST: Ability = Ability::triggered(&EXILED_THIS_WAY)
    .in_zones(ZoneSet::of(Zone::Exile))
    .effect(&MADNESS_CAST_EFFECT);

impl Ability {
    /// Madness's discard ([CR 702.35a]): "If a player would discard this card, that player
    /// discards it, but exiles it instead of putting it into their graveyard". It works in the
    /// hand. The face also lists [`crate::CastingOption::Madness`] with the madness cost, which
    /// supplies the cast ([`MADNESS_CAST`]) and says the keyword line. Fiery Temper, Basking
    /// Rootwalla, Anje's Ravager's discarded cards and Arrogant Wurm have madness.
    ///
    /// [CR 702.35a]: https://yawgatog.com/resources/magic-rules/#R70235a
    pub const fn madness() -> Ability {
        Ability::replacing(&MADNESS_DISCARD).in_hand()
    }

    /// Whether this ability is madness's discard ([`Ability::madness`]), which the face's
    /// [`crate::CastingOption::Madness`] line says.
    pub const fn is_madness(&self) -> bool {
        matches!(
            self.replacement(),
            Some(Replacement {
                replaces: Replaced::Discarded,
                rewrite: Rewrite::Madness,
            })
        )
    }

    /// "Splice onto [quality] [cost]" ([CR 702.47a]): "Splice is a static ability that
    /// functions while a card is in your hand. 'Splice onto [quality] [cost]' means 'You may
    /// reveal this card from your hand as you cast a [quality] spell. If you do, that spell
    /// gains the text of this card's rules text and you pay [cost] as an additional cost to cast
    /// that spell.'" The text added is the card's spell ability. Glacial Ray, Through the
    /// Breach, Desperate Ritual and Goryo's Vengeance splice onto Arcane.
    ///
    /// [CR 702.47a]: https://yawgatog.com/resources/magic-rules/#R70247a
    pub const fn splice_onto(quality: &'static Filter, cost: ManaCost) -> Ability {
        Ability {
            of_kind: OfKind::Splice(quality),
            cost: Cost::mana(cost),
            ..Ability::of(AbilityKind::Static).in_hand()
        }
    }

    /// The spells this card splices onto and its splice cost, if this ability is splice
    /// ([`Ability::splice_onto`]).
    pub const fn splice(&self) -> Option<(&'static Filter, ManaCost)> {
        if let OfKind::Splice(quality) = self.of_kind {
            Some((quality, self.cost.mana))
        } else {
            None
        }
    }
}
