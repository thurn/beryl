//! Gift ([CR 702.174a]): "Gift is a keyword that represents two abilities. It is written “Gift
//! a [something].” The first ability is a static ability that functions while the card with
//! gift is on the stack, and the second is either an ability that functions while the card
//! with gift is on the stack or a triggered ability that functions while the card with gift is
//! on the battlefield." The first is the casting option [`crate::CastingOption::Gift`]; the
//! builders here make the second. The effects each kind of gift names are in
//! `vellum_card_shared`'s `tokens`, which can see the tokens they create.
//!
//! [CR 702.174a]: https://yawgatog.com/resources/magic-rules/#R702174a

use crate::Behavior;
use crate::cost::CastingKind;
use crate::effect::{Amount, Condition, Effect, Players};
use crate::trigger::Trigger;

use super::Ability;

/// The condition of both forms of gift's second ability: "if its gift cost was paid", which
/// Oracle text writes "if the gift was promised" (see CR 702.174k).
static PROMISED: Condition = Condition::Paid(CastingKind::Gift);

impl Ability {
    /// Gift's second ability on a permanent ([CR 702.174b]): "When this permanent enters, if
    /// its gift cost was paid, [effect]." `effect` is the gift, one of `tokens`' `GIFT_A_CARD`
    /// and the rest, whose player is [`Players::GiftRecipient`]. List it first among the
    /// face's abilities, with [`crate::CastingOption::Gift`] among its casting options, as
    /// Scrapshooter's "Gift a card", Starforged Sword's "Gift a tapped Fish" and Octomancer's
    /// "Gift an Octopus" are written.
    ///
    /// [CR 702.174b]: https://yawgatog.com/resources/magic-rules/#R702174b
    pub const fn gift_enters(effect: &'static Effect) -> Ability {
        Ability::triggered(&Trigger::ENTERS)
            .only_if(&PROMISED)
            .effect(effect)
    }

    /// The gift this ability gives, if it is or holds gift's second ability: the
    /// permanent's trigger ([`Ability::gift_enters`]), or the spell ability of an instant or
    /// sorcery whose first instruction is the gift ([`Effect::gift_promised`]). Its effect
    /// names [`Players::GiftRecipient`], and `true` says it is the permanent's trigger, whose
    /// whole text is the keyword's line.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "any other effect is no gift's spell ability"
    )]
    pub fn gift(&self) -> Option<(&'static Effect, bool)> {
        let Behavior::Data(effect) = self.body() else {
            return None;
        };
        if self.condition() == Some(&PROMISED) && gives_gift(effect) {
            return Some((effect, true));
        }
        match effect {
            Effect::Sequence([first, ..]) if self.kind() == crate::AbilityKind::Spell => {
                first.promised_gift().map(|gift| (gift, false))
            }
            _ => None,
        }
    }
}

impl Effect {
    /// Gift's second ability on an instant or sorcery ([CR 702.174b]): "If this spell's gift
    /// cost was paid, [effect]." It is the first instruction of the spell ability, so it
    /// happens before the spell's other effects ([CR 702.174j]): "For instant and sorcery
    /// spells, the effect of a gift ability always happens before any other spell abilities of
    /// the card." `gift` is one of `tokens`' `GIFT_A_CARD` and the rest. Into the Flood Maw's
    /// spell ability is `sequence(&[Effect::gift_promised(&GIFT_A_TAPPED_FISH), ...])`, and
    /// the face lists [`crate::CastingOption::Gift`].
    ///
    /// [CR 702.174b]: https://yawgatog.com/resources/magic-rules/#R702174b
    /// [CR 702.174j]: https://yawgatog.com/resources/magic-rules/#R702174j
    pub const fn gift_promised(gift: &'static Effect) -> Effect {
        Effect::If {
            condition: Condition::Paid(CastingKind::Gift),
            then: gift,
            otherwise: None,
        }
    }

    /// The gift, if this is [`Effect::gift_promised`] of one.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "any other effect is no promised gift"
    )]
    pub fn promised_gift(&self) -> Option<&'static Effect> {
        match *self {
            Effect::If {
                condition: Condition::Paid(CastingKind::Gift),
                then,
                otherwise: None,
            } if gives_gift(then) => Some(then),
            _ => None,
        }
    }
}

/// Whether `effect` is one of the gifts of CR 702.174d–i, given to the chosen player.
fn gives_gift(effect: &Effect) -> bool {
    matches!(
        *effect,
        Effect::Draw {
            player: Players::GiftRecipient,
            count: Amount::Fixed(1),
        } | Effect::ExtraTurn(Players::GiftRecipient, None)
            | Effect::CreateTokens {
                player: Players::GiftRecipient,
                count: Amount::Fixed(1),
                ..
            }
            | Effect::CreateTappedTokens {
                player: Players::GiftRecipient,
                count: Amount::Fixed(1),
                ..
            }
    )
}
