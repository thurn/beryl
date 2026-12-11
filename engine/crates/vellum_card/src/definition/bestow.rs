//! Bestow's face: the Aura a card with bestow is while it is cast bestowed and while the
//! permanent it becomes stays bestowed, and the enchant ability that Aura gains.

use crate::ability::Ability;
use crate::characteristics::{Subtype, Subtypes, Types};
use crate::cost::CastingOption;
use crate::definition::FaceUse;
use crate::target::TargetSpec;
use crate::words::SubtypeWords;

use super::Face;

/// The "enchant creature" a bestowed Aura spell gains ([CR 702.103b]): "As a spell cast
/// bestowed is put onto the stack, it becomes an Aura enchantment and gains enchant creature."
/// A face cast bestowed answers it as its spell ability ([`Face::spell_ability`]), so its
/// spell targets a creature and enters attached to it, and the state-based actions read it as
/// the bestowed Aura's enchant ability ([`Face::enchant_spec`]).
///
/// [CR 702.103b]: https://yawgatog.com/resources/magic-rules/#R702103b
pub static BESTOW_ENCHANT: Ability = Ability::spell().target(&BESTOW_ENCHANT_SPEC);

/// The target of [`BESTOW_ENCHANT`]: a creature.
static BESTOW_ENCHANT_SPEC: TargetSpec = TargetSpec::creature();

impl Face {
    /// The bestowed characteristics of this face, which lists [`CastingOption::Bestow`]: the
    /// definition's next face, at [`crate::FaceIx::BESTOWED`], as Springheart Nantuko's,
    /// Boon Satyr's and Nighthowler's definitions list it. It is an Aura enchantment and no
    /// creature, with no power or toughness and no creature types, because becoming an Aura
    /// enchantment replaces the card's types ([CR 205.1a]): "Some effects set an object's card
    /// type. In most such cases, the new card type(s) replaces any existing card types." A
    /// bestowed spell "becomes an Aura enchantment and gains enchant creature"
    /// ([CR 702.103b]). Its
    /// name, colors, mana cost, keywords and abilities are this face's, and it gains enchant
    /// creature ([`BESTOW_ENCHANT`]).
    ///
    /// Copies read the face that is up, so a copy of a bestowed spell is bestowed too
    /// ([CR 702.103c]): "If a bestowed Aura spell is copied, the copy is also a bestowed Aura
    /// spell."
    ///
    /// # Panics
    ///
    /// As the definition compiles, if this face lists no bestow.
    ///
    /// [CR 205.1a]: https://yawgatog.com/resources/magic-rules/#R2051a
    /// [CR 702.103b]: https://yawgatog.com/resources/magic-rules/#R702103b
    /// [CR 702.103c]: https://yawgatog.com/resources/magic-rules/#R702103c
    #[must_use]
    pub const fn bestowed(&self) -> Self {
        assert!(
            self.has_bestow(),
            "a bestowed face is made of a face that lists a bestow"
        );
        Self {
            name: self.name,
            cost: self.cost,
            has_mana_cost: self.has_mana_cost,
            supertypes: self.supertypes,
            types: Types::ENCHANTMENT,
            subtypes: SubtypeWords::new(Subtypes::of(&[Subtype::Aura])),
            colors: self.colors,
            power: None,
            toughness: None,
            loyalty: None,
            defense: None,
            keywords: self.keywords,
            abilities: self.abilities,
            casting: self.casting,
            use_of_face: FaceUse::Bestowed,
            additional_cost: self.additional_cost,
            grants: self.grants,
            excepts: self.excepts,
            flavor_words: self.flavor_words,
        }
    }

    /// Whether this face lists [`CastingOption::Bestow`], so its definition supplies the
    /// bestowed face after it.
    pub const fn has_bestow(&self) -> bool {
        let mut i = 0;
        while i < self.casting.len() {
            if matches!(self.casting[i], CastingOption::Bestow(_)) {
                return true;
            }
            i += 1;
        }
        false
    }

    /// Whether this is a card's bestowed face ([`Face::bestowed`]), which a cast chooses with
    /// its [`CastingOption::Bestow`] and only so.
    #[inline]
    pub const fn is_bestowed(&self) -> bool {
        matches!(self.use_of_face, FaceUse::Bestowed)
    }

    /// What this face's enchant ability lets it target and enchant: the first target of its
    /// spell ability, which is an Aura's enchant ability ([CR 303.4a]): "An Aura spell
    /// requires a target, which is defined by its enchant ability." A bestowed face's is
    /// the enchant creature it gains ([`BESTOW_ENCHANT`]).
    ///
    /// [CR 303.4a]: https://yawgatog.com/resources/magic-rules/#R3034a
    pub fn enchant_spec(&self) -> Option<&'static TargetSpec> {
        self.spell_ability()?.targets().first()
    }
}
