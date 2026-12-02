//! A mana ability that does something more than add its mana, as "{T}: Add {C}{C}. This land
//! deals 2 damage to you." says.

use super::{Ability, AbilityKind, Behavior};
use crate::cost::Cost;
use crate::effect::{Effect, Players};

/// The builder and reader of a mana ability's instructions after its mana.
impl Ability {
    /// A mana ability whose effect adds mana and then does more
    /// ([CR 605.1a](https://yawgatog.com/resources/magic-rules/#R6051a)): an activated ability
    /// that "could add mana to a player's mana pool when it resolves" is a mana ability whatever
    /// else it does. `body` is a [`sequence`](crate::effect::build::sequence) whose first
    /// instruction adds the ability's mana for its controller
    /// ([`add_mana`](crate::effect::build::add_mana) with [`you`](crate::effect::build::you)),
    /// which is what the ability is known to produce ([`Ability::produces`]); the rest happen as
    /// the ability resolves. Ancient Tomb's is `sequence(&[add_mana(you(), {C}{C}),
    /// deal_damage_to(you(), 2)])`, as are the pain lands' and Tarnished Citadel's.
    ///
    /// A const fn cannot make a reference to a sequence it builds from an argument, so the card
    /// writes the whole body, and the builder checks its first instruction.
    ///
    /// # Panics
    ///
    /// As the definition compiles, if `body` is not such a sequence of at least two
    /// instructions.
    pub const fn mana_then(cost: Cost, body: &'static Effect) -> Ability {
        let Effect::Sequence(effects) = body else {
            panic!("a mana ability that does more is a sequence");
        };
        let [
            Effect::AddMana {
                player: Players::You,
                mana,
            },
            rest @ ..,
        ] = effects
        else {
            panic!("its first instruction adds the ability's mana for its controller");
        };
        assert!(
            !rest.is_empty(),
            "a mana ability that does nothing more is `Ability::mana`"
        );
        Ability {
            body: Behavior::Data(body),
            ..Ability::mana(cost, *mana)
        }
    }

    /// Of a mana ability [`Ability::mana_then`] makes, the instructions after its mana, which
    /// the mana solver counts as the price of tapping its source. Empty for any other ability.
    #[inline]
    pub const fn after_mana(&self) -> &'static [Effect] {
        if !matches!(self.kind, AbilityKind::Mana) {
            return &[];
        }
        match self.body {
            Behavior::Data(Effect::Sequence([Effect::AddMana { .. }, rest @ ..])) => rest,
            Behavior::Data(_) | Behavior::Custom(_) => &[],
        }
    }
}
