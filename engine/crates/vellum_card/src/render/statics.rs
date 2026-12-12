//! Wording for static abilities and their conditions.

use crate::{
    Ability, Amount, Condition, LayerSpec, Modification, Objects, PlayerDesignation, Players,
    Types, Zone, ZoneSet,
};

use super::Ctx;
use super::filters::Kind;
use super::words::with_article;

impl Ctx {
    /// A static ability's clauses: what its continuous effect does, or the rule it changes,
    /// "as long as" its condition holds
    /// ([CR 604.1](https://yawgatog.com/resources/magic-rules/#R6041)).
    pub(super) fn static_clauses(&mut self, ability: &Ability) -> Vec<String> {
        let (condition, text) = if let Some(layer) = ability.layer() {
            if layer.is_off_battlefield_self_static() {
                return vec![self.off_battlefield_static(layer)];
            }
            if let Some(text) = self.below_devotion(layer) {
                return vec![text];
            }
            (layer.condition, self.layered(layer))
        } else if let Some(rule) = ability.rule() {
            // A spell's own ability, "This spell costs {1} less to cast for each creature on
            // the battlefield.", which works on the stack (CR 113.6).
            let text = if let crate::Governed::SpellCosts { change, .. } = rule.what
                && ability.zones().includes(ZoneSet::STACK)
                && !ability.zones().contains(Zone::Battlefield)
            {
                self.own_spell_cost(change)
            } else {
                self.rule_change(rule)
            };
            Self::rule_condition(ability.condition().copied(), rule, text)
        } else if let Some(spells) = ability.graveyard_cast() {
            let noun = self.noun(*spells, Kind::Spell).singular(Kind::Spell);
            (
                None,
                format!(
                    "once during each of your turns, you may cast {} from your graveyard",
                    with_article(&noun)
                ),
            )
        } else if let Some(quality) = ability.bands_with() {
            let noun = self.noun(*quality, Kind::Permanent).plural(Kind::Permanent);
            (None, format!("bands with other {noun}"))
        } else if ability.forbids_spending_mana() {
            (None, "you can't spend mana to cast this spell".to_owned())
        } else if let Some(text) = super::card::self_cast_line(ability) {
            (ability.condition().copied(), text)
        } else if ability.permits_cast_while_searching() {
            (
                None,
                "while you're searching your library, you may cast this card from your library"
                    .to_owned(),
            )
        } else {
            (None, String::new())
        };
        match condition {
            // "This spell costs {3} less to cast if you control a creature with power 4 or
            // greater.": a spell's own cost change, which works on the stack, with its condition
            // after it.
            Some(condition)
                if ability.rule().is_some_and(|rule| {
                    matches!(rule.what, crate::Governed::SpellCosts { .. })
                }) && ability.zones().includes(ZoneSet::STACK)
                    && !ability.zones().contains(Zone::Battlefield) =>
            {
                let condition = self.condition(condition);
                vec![format!("{text} if {condition}")]
            }
            Some(
                condition @ Condition::Compare(
                    Amount::Count(Objects::InZoneOf {
                        zone: Zone::Graveyard,
                        ..
                    }),
                    _,
                    Amount::Fixed(_),
                ),
            ) if ability.layer().is_some() => {
                let condition = self.condition(condition);
                vec![format!("{text} as long as {condition}")]
            }
            // "During your turn, this creature has first strike and deathtouch."
            Some(Condition::TurnOf(Players::You)) if ability.layer().is_some() => {
                vec![format!("during your turn, {text}")]
            }
            Some(condition @ Condition::Holds(_, PlayerDesignation::CitysBlessing)) => {
                vec![format!("{text} as long as {}", self.condition(condition))]
            }
            // "As long as this creature is on the battlefield, it's a land in addition to its
            // other types": the object names itself in the condition, and "it" after.
            Some(Condition::OnBattlefield(Objects::This))
                if ability.layer().is_some() && text.starts_with(&format!("{} is ", self.this)) =>
            {
                let rest = &text[self.this.len() + " is ".len()..];
                vec![format!(
                    "as long as {} is on the battlefield, it's {rest}",
                    self.this
                )]
            }
            Some(condition) => {
                let condition = self.condition(condition);
                let clause = if condition.starts_with("any player controls ") {
                    format!("{text} as long as {condition}")
                } else {
                    let names_source =
                        ability.layer().is_some() && condition.starts_with(&self.this);
                    let rest = text
                        .strip_prefix(&self.this)
                        .filter(|rest| names_source && rest.starts_with(' '));
                    match rest {
                        Some(rest) => format!("as long as {condition}, it{rest}"),
                        None => format!("as long as {condition}, {text}"),
                    }
                };
                vec![clause]
            }
            None => vec![text],
        }
    }

    /// "As long as [name] isn't on the battlefield, it's a 1/1 Insect creature in
    /// addition to its other types."
    pub(super) fn off_battlefield_static(&mut self, layer: &LayerSpec) -> String {
        let name = self.this.clone();
        let text = creature_description(layer, &self.words).map_or_else(
            || {
                let saved = self.this_is_it;
                self.this_is_it = true;
                let text = self.layered(layer);
                self.this_is_it = saved;
                text
            },
            |creature| {
                format!(
                    "it's {} in addition to its other types",
                    with_article(&creature)
                )
            },
        );
        format!("as long as {name} isn't on the battlefield, {text}")
    }
}

/// Combine the power, toughness and subtype of an added creature type into one noun.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "any other modification goes through the general static ability renderer"
)]
fn creature_description(layer: &LayerSpec, words: &crate::Words) -> Option<String> {
    let mut adds_creature = false;
    let mut subtype = None;
    let mut pt = None;
    for &modification in layer.modifications {
        match modification {
            Modification::AddTypes(types) if types == Types::CREATURE && !adds_creature => {
                adds_creature = true;
            }
            Modification::AddSubtypeWord(word) if subtype.is_none() => {
                subtype = Some(word.read(words).name());
            }
            Modification::SetBasePt(&Amount::Fixed(power), &Amount::Fixed(toughness))
                if pt.is_none() =>
            {
                pt = Some(format!("{power}/{toughness}"));
            }
            _ => return None,
        }
    }
    if !adds_creature {
        return None;
    }
    let mut description = String::new();
    if let Some(pt) = pt {
        description.push_str(&pt);
        description.push(' ');
    }
    if let Some(subtype) = subtype {
        description.push_str(subtype);
        description.push(' ');
    }
    description.push_str("creature");
    Some(description)
}
