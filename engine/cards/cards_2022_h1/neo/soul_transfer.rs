// Generated from the card store by `just card header`: notes go below the end marker.
//! Soul Transfer {1}{B}{B}
//! Sorcery
//!
//! Choose one. If you control an artifact and an enchantment as you cast this spell, you may choose both instead.
//! • Exile target creature or planeswalker.
//! • Return target creature or planeswalker card from your graveyard to your hand.
// End of the generated card header.

use crate::prelude::*;

const CREATURE_OR_PLANESWALKER: Types = Types::CREATURE.union(Types::PLANESWALKER);
const CONTROLS_ARTIFACT: Condition = Condition::Compare(
    Amount::Count(&permanents(Filter::All(&[
        yours(),
        Filter::Types(Types::ARTIFACT),
    ]))),
    Comparison::AtLeast,
    Amount::Fixed(1),
);
const CONTROLS_ENCHANTMENT: Condition = Condition::Compare(
    Amount::Count(&permanents(Filter::All(&[
        yours(),
        Filter::Types(Types::ENCHANTMENT),
    ]))),
    Comparison::AtLeast,
    Amount::Fixed(1),
);

pub static CARD: CardDef = Printed::SoulTransfer
    .abilities(&[Ability::modal(&Modal {
        tiered: false,
        choose: 1,
        repeat: false,
        extra: Some(&ExtraModes {
            condition: Condition::All(&[CONTROLS_ARTIFACT, CONTROLS_ENCHANTMENT]),
            max: 2,
            optional: true,
        }),
        modes: &[
            Mode::new(
                &exile(target()),
                &[TargetSpec::permanent(Filter::Types(
                    CREATURE_OR_PLANESWALKER,
                ))],
            ),
            Mode::new(
                &return_to_hand(target()),
                &[TargetSpec::graveyard_card(Filter::All(&[
                    Filter::Types(CREATURE_OR_PLANESWALKER),
                    yours(),
                ]))],
            ),
        ],
        spree: false,
    })])
    .card();
