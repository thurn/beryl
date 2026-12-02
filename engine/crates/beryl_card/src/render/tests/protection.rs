use crate::prelude::{Ability, LayerSpec, Modification, Protection, SourceClass, this};
use crate::render::render_ability;

/// Protection from a class of source ([`Protection::From`]), as each card that has one prints
/// it: Emrakul, the Aeons Torn's colored spells, Beloved Chaplain's creatures, Emrakul, the
/// Promised End's instants and Tel-Jilad Chosen's artifacts.
#[test]
fn protection_from_a_class_renders_as_its_oracle_words() {
    macro_rules! protection {
        ($class:ident) => {
            Ability::static_ability(&LayerSpec {
                affected: this(),
                condition: None,
                modifications: &[Modification::AddProtection(Protection::From(
                    SourceClass::$class,
                ))],
            })
        };
    }
    static CASES: [(Ability, &str); 4] = [
        (
            protection!(ColoredSpells),
            "Protection from spells that are one or more colors",
        ),
        (protection!(Creatures), "Protection from creatures"),
        (protection!(Instants), "Protection from instants"),
        (protection!(Artifacts), "Protection from artifacts"),
    ];
    for (ability, words) in &CASES {
        assert_eq!(render_ability(ability), *words);
    }
}
