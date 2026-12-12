//! A token whose power and toughness are each the X it was created with: the X/X tokens
//! [`crate::Effect::CreateSizedTokens`] creates.

use super::{Ability, AbilityKind};
use crate::continuous::{LayerSpec, Modification};
use crate::effect::{Amount, Objects};

/// "Its power and toughness are each equal to its X": X is the number the token remembers from
/// the effect that created it.
static SIZED_BY_X: LayerSpec = LayerSpec {
    affected: Objects::This,
    condition: None,
    modifications: &[Modification::SetPt(&Amount::X, &Amount::X)],
};

impl Ability {
    /// The characteristic-defining ability of an X/X token ([CR 111.3]): "The spell or ability
    /// that creates a token may define the values of any number of characteristics for the
    /// token. This becomes the token's “text.” The characteristic values defined this way are
    /// the token's copiable values." Its power and toughness are each the X its creator
    /// settled ([`crate::effect::SizedTokens`]), which the token remembers, and which a copy
    /// of it copies. It prints nothing: the creating effect says "an X/X". Shark Typhoon's
    /// Shark, Hydra Broodmaster's Hydra and Quartzwood Crasher's Dinosaur have it.
    ///
    /// [CR 111.3]: https://yawgatog.com/resources/magic-rules/#R1113
    pub const fn sized_by_x() -> Ability {
        Ability::static_ability(&SIZED_BY_X)
    }

    /// Whether this is [`Ability::sized_by_x`].
    pub const fn is_sized_by_x(&self) -> bool {
        matches!(self.kind(), AbilityKind::Static)
            && matches!(
                self.layer(),
                Some(LayerSpec {
                    affected: Objects::This,
                    condition: None,
                    modifications: [Modification::SetPt(Amount::X, Amount::X)],
                })
            )
    }
}
