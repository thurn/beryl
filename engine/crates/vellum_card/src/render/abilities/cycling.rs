//! Cycling and typecycling keyword lines.

use super::{
    Ability, Cost, CostPart, Ctx, Filter, capitalized, mana_text, supertypes, types, with_article,
};
use crate::words::Words;

impl Ctx {
    pub(super) fn cycling_line(&mut self, ability: &Ability, reminder: bool) -> Option<String> {
        let cost = ability.cost();
        if !ability.is_cycling() {
            return None;
        }
        let mana = mana_text(cost.mana);
        let Some(filter) = ability.typecycling_filter() else {
            let [parts @ .., CostPart::DISCARD] = cost.parts() else {
                unreachable!("cycling costs end with discarding this card");
            };
            if parts.is_empty() {
                return Some(format!("Cycling {mana}"));
            }
            let payment = self.cost_text(&Cost::of(cost.mana, parts));
            let keyword = format!("Cycling—{payment}.");
            return Some(if reminder {
                format!("{keyword} ({payment}, Discard this card: Draw a card.)")
            } else {
                keyword
            });
        };
        let quality = typecycling_type(filter, &self.words);
        let name = capitalized(&quality);
        if !reminder {
            return Some(format!("{name}cycling {mana}"));
        }
        let card = with_article(&format!("{quality} card"));
        Some(format!(
            "{name}cycling {mana} ({mana}, Discard this card: Search your library for {card}, \
             reveal it, put it into your hand, then shuffle.)"
        ))
    }
}

/// The type named in a typecycling keyword and its reminder text, in keyword order.
/// The search reads each subtype through the same text changes ([CR 612.1]).
///
/// [CR 612.1]: https://yawgatog.com/resources/magic-rules/#R6121
fn typecycling_type(filter: Filter, words: &Words) -> String {
    match filter {
        Filter::SubtypeWord(word) => word.read(words).name().to_owned(),
        Filter::Types(card_type) => types(card_type).join(" "),
        Filter::Supertypes(supertype) => supertypes(supertype).join(" "),
        Filter::All(parts) => parts
            .iter()
            .map(|&part| typecycling_type(part, words))
            .collect::<Vec<_>>()
            .join(" "),
        Filter::Any
        | Filter::Keywords(_)
        | Filter::ColorWords(_)
        | Filter::Colorless
        | Filter::Colored
        | Filter::Whose(_)
        | Filter::Owned(_)
        | Filter::Tapped
        | Filter::AttackedThisTurn
        | Filter::EnteredThisTurn
        | Filter::WithCounter(_)
        | Filter::Token
        | Filter::Commander
        | Filter::Named(_)
        | Filter::SameNameAs(_)
        | Filter::HasChosenName
        | Filter::ManaValueAtMost(_)
        | Filter::ManaCostIs(_)
        | Filter::PowerAtMost(_)
        | Filter::PowerAtLeast(_)
        | Filter::ToughnessAtMost(_)
        | Filter::ManaValueAtMostX
        | Filter::ManaValueAtMostPower
        | Filter::PowerLessThanThis
        | Filter::Renowned
        | Filter::Unpaired
        | Filter::RingBearer(_)
        | Filter::FaceDown
        | Filter::Saddled
        | Filter::ManaValueIs(_)
        | Filter::ManaValueGreaterThan(_)
        | Filter::ManaValueAtMostOf(_)
        | Filter::Not(_)
        | Filter::AnyOf(_)
        | Filter::InZone(_)
        | Filter::Attacking
        | Filter::Unblocked => unreachable!("a typecycling filter names only types"),
    }
}
