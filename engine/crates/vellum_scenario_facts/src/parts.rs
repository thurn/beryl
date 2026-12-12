//! The facts of a casting option, a target and mana.

use super::{
    CastingFacts, CastingOption, CostFacts, ManaColor, ManaCost, ManaFacts, ManaSet, TargetFacts,
    TargetSpec, cost_facts, part_facts, variant,
};

/// `None` for a cost of nothing.
pub(crate) fn casting_facts(bit: usize, option: CastingOption) -> CastingFacts {
    CastingFacts {
        bit,
        keyword: variant(&option.option_kind()),
        alternative: option.is_alternative(),
        conditional: matches!(
            option,
            CastingOption::Alternative {
                condition: Some(_),
                ..
            }
        ),
        cost: CostFacts {
            mana: mana_text(option.cost()),
            parts: option.parts().iter().map(part_facts).collect(),
        },
        turn_up: if let CastingOption::Morph(cost) = option {
            cost_facts(&cost)
        } else {
            None
        },
        ability: match option {
            CastingOption::Overload { ability, .. } => Some(format!("Own {}", ability.get())),
            _ => None,
        },
    }
}

pub(crate) fn target_facts(spec: &TargetSpec) -> TargetFacts {
    TargetFacts {
        kind: variant(&spec.kind),
        count: spec.count,
        optional: spec.optional,
        other: spec.other,
    }
}

const COLORS: [(ManaColor, &str); 6] = [
    (ManaColor::White, "W"),
    (ManaColor::Blue, "U"),
    (ManaColor::Black, "B"),
    (ManaColor::Red, "R"),
    (ManaColor::Green, "G"),
    (ManaColor::Colorless, "C"),
];

pub(crate) fn mana_facts(mana: ManaSet) -> ManaFacts {
    ManaFacts {
        colors: COLORS
            .iter()
            .filter(|(color, _)| mana.includes(*color))
            .map(|(color, _)| variant(color))
            .collect(),
        amount: mana.amount,
    }
}

/// A mana cost in Scryfall's notation, as "{X}{2}{W}{U}" or "{1}{W/B}{W/B}", as the card
/// renderer writes it; `None` for no mana at all.
pub(crate) fn mana_text(cost: ManaCost) -> Option<String> {
    (!cost.is_zero()).then(|| vellum_card::render::mana_text(cost))
}
