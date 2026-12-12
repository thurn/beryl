//! The templates of an ability's parts: its cost ([`Cost`]), its trigger ([`Trigger`]),
//! what a static ability does to objects ([`LayerSpec`]), a replacement ([`Replacement`]),
//! and the whole ability as one paragraph. A rule change's template is in `rules.rs`.

use super::Ctx;
use super::designations::roman;
use super::filters::Kind;
use super::words::{
    capitalized, colors, keywords, list, mana_text, protection, pt_change, sentence, supertypes,
    types, with_article,
};
use crate::ability::{Ability, AbilityKind, Behavior, Timing};
use crate::continuous::{LayerSpec, Modification, Replacement, Rewrite};
use crate::cost::{CastingKind, Cost, CostPart, ESCAPE_EXILES, Measure};
use crate::effect::{Amount, Condition, Effect, Objects};
use crate::filter::Filter;
use crate::ids::{Zone, ZoneSet};
use crate::index::GrantIx;
use crate::trigger::{Subject, TriggerEvent};
mod backup;
mod commander;
pub(super) mod counters;
mod craft;
mod cycling;
mod dies;
mod encore;
mod entry;
mod gift;
mod graveyard_returns;
mod growth;
mod hideaway;
mod keywords;
mod permanent_costs;
mod soulbond;
pub(super) use commander::says_the_next;
pub(super) use entry::fabricate_choice;
pub(super) use permanent_costs::{blitz_line, cast_self_using, permissions_using};

impl Ctx {
    /// One ability as its paragraph of rules text, each clause a sentence.
    pub(super) fn paragraph(&mut self, ability: &Ability) -> String {
        // The text of an ability that works only in a graveyard (CR 113.6b) calls its card
        // this card, as in "return this card from your graveyard to the battlefield".
        let away = ability.zones() == ZoneSet::GRAVEYARD && !self.in_graveyard;
        let this = away.then(|| std::mem::replace(&mut self.this, "this card".to_owned()));
        self.in_graveyard |= away;
        self.power_is_x = false;
        let mut text = self.paragraph_here(ability);
        if std::mem::take(&mut self.power_is_x)
            && let Some(sentence) = text.strip_suffix('.')
        {
            text = format!("{sentence}, where X is {}'s power.", self.this);
        }
        let text = self.apply_designation(ability, text);
        if let Some(this) = this {
            (self.this, self.in_graveyard) = (this, false);
        }
        text
    }

    /// A modal ability's paragraph: "Choose one —" and its modes, after the cost of an
    /// activated one ("{2}, Sacrifice this artifact: Choose one —").
    fn modal_paragraph(&mut self, ability: &Ability, modal: &crate::Modal) -> String {
        if ability.kind() == AbilityKind::Activated {
            let cost = self.cost_text(ability.cost());
            format!("{cost}: {}", self.modal(modal, modal.modes.iter()))
        } else {
            self.modal(modal, modal.modes.iter())
        }
    }

    pub(super) fn paragraph_here(&mut self, ability: &Ability) -> String {
        if let Some(modal) = ability.modes() {
            return self.modal_paragraph(ability, modal);
        }
        self.begin(ability.targets(), ability.trigger());
        self.ability = Some(*ability);
        if let Some(text) = self.designation_paragraph(ability) {
            return text;
        }
        if let Some(text) = self.level_symbol_paragraph(ability) {
            return text;
        }
        if let Some(text) = self.station_symbol_paragraph(ability) {
            return text;
        }
        if let Some(keyword) =
            (self.protection_line(ability)).or_else(|| self.keyword_line(ability, true))
        {
            return keyword;
        }
        if let Some(condition) = ability.companion_condition() {
            return format!("Companion — {}", sentence(&self.deck_condition(condition)));
        }
        if let Some(opening) = ability.opening_hand_action() {
            return self.opening_hand(opening);
        }
        if let Some(room) = ability.room_of() {
            return self.room(room, ability);
        }
        if let Some((first, last)) = ability.chapter_numbers() {
            let chapters = (first..=last).map(roman).collect::<Vec<_>>().join(", ");
            return format!("{chapters} — {}", sentences(&self.body(ability.body())));
        }
        let clauses = match ability.kind() {
            AbilityKind::Spell => {
                if let Some(enchant) = self.enchant(ability) {
                    return enchant;
                }
                // The gift, the first instruction, is said by the keyword's line.
                if let Some((_, false)) = ability.gift()
                    && let Behavior::Data(Effect::Sequence([_, rest @ ..])) = ability.body()
                {
                    self.effect(&Effect::Sequence(rest))
                } else {
                    self.body(ability.body())
                }
            }
            AbilityKind::Activated => {
                let cost = self.cost_text(ability.cost());
                // A cost that sacrifices the object, or removes counters from it, names it, so
                // its effect says "it": "Sacrifice this creature: It deals 1 damage to any
                // target.", "Remove two +1/+1 counters from this creature: Regenerate it."
                self.this_is_it = ability.cost().parts().iter().any(|part| {
                    matches!(
                        part,
                        CostPart::This(
                            crate::cost::CostAction::Sacrifice
                                | crate::cost::CostAction::RemoveCounters(..)
                        )
                    )
                });
                let body = self.body(ability.body());
                self.this_is_it = false;
                let prefix = if ability.is_channel() {
                    "Channel — "
                } else {
                    limit_keyword(ability.limit())
                };
                let mut text = format!("{prefix}{cost}: {}", sentences(&body));
                self.activation_instructions(ability, &mut text);
                return text;
            }
            AbilityKind::Mana => {
                let cost = self.cost_text(ability.cost());
                let prefix = limit_keyword(ability.limit());
                let mut text = format!("{prefix}{cost}: {}", sentences(&self.body(ability.body())));
                if let Some(&filter) = ability.only_if_you_control() {
                    let noun = self
                        .noun(filter, Kind::Permanent)
                        .indefinite(Kind::Permanent);
                    text.push_str(" Activate only if you control ");
                    text.push_str(&noun);
                    text.push('.');
                }
                if let Some(&condition) = ability.condition() {
                    text.push_str(" Activate only if ");
                    text.push_str(&self.condition(condition));
                    text.push('.');
                }
                if let Some(restriction) = ability.spend() {
                    text.push(' ');
                    text.push_str(&self.spend_only(restriction));
                }
                if ability.timing() == Timing::AsInstant {
                    text.push_str(" Activate only as an instant.");
                }
                self.limit_reminder(ability, &mut text);
                return text;
            }
            AbilityKind::Triggered => self.triggered(ability),
            AbilityKind::Static => self.static_clauses(ability),
            AbilityKind::Replacement => self.replacement(ability),
            AbilityKind::ManaChange => {
                let change = ability.changes_mana().expect("mana change ability");
                vec![self.mana_change_clause(change)]
            }
        };
        sentences(&clauses)
    }

    /// What a spell or an ability does: its effect's clauses, or a marked placeholder for a
    /// Rust body, which has no text to render.
    pub(super) fn body(&mut self, body: Behavior) -> Vec<String> {
        match body {
            Behavior::Data(effect) => self.effect(effect),
            Behavior::Custom(_) => vec!["[custom ability]".to_owned()],
        }
    }

    /// A triggered ability's clauses ([CR 603.1](https://yawgatog.com/resources/magic-rules/#R6031)):
    /// "Triggered abilities have a trigger condition and an effect. They are written as
    /// '[When/Whenever/At] [trigger condition or event], [effect]. [Instructions (if
    /// any).]'"
    pub(super) fn triggered(&mut self, ability: &Ability) -> Vec<String> {
        let Some(trigger) = ability.trigger() else {
            return self.body(ability.body());
        };
        let lead = self.trigger_text(trigger);
        let lead = self.trigger_condition(lead, ability);
        // A state trigger about the object names it, so its instructions say "it": "When
        // Dark Depths has no ice counters on it, sacrifice it." An intervening paid-cost
        // condition on this object also refers to it as "it" when the body immediately deals
        // damage: "When this creature enters, if it was kicked with its {R} kicker, it deals 2
        // damage to any target."
        self.this_is_it = matches!(
            trigger.event,
            TriggerEvent::State(&Condition::Compare(Amount::Counters(Objects::This, _), ..))
        ) || (matches!(trigger.subject, Subject::This)
            && matches!(ability.condition(), Some(Condition::Paid(_)))
            && matches!(ability.body(), Behavior::Data(Effect::DealDamage { .. })))
            // "Whenever this creature is dealt damage, it deals that much damage to any target."
            || (matches!(trigger.subject, Subject::This)
                && matches!(trigger.event, TriggerEvent::IsDealtDamage { .. }))
            // "Whenever this creature blocks, it gets +1/+1 until end of turn."
            || (matches!(trigger.subject, Subject::This)
                && matches!(trigger.event, TriggerEvent::Blocks))
            // "When this Spacecraft enters, it deals damage equal to ...", where no intervening
            // "if" has called it "it" already.
            || (matches!(trigger.subject, Subject::This)
                && trigger.event == TriggerEvent::Enters
                && ability.condition().is_none()
                && matches!(ability.body(), Behavior::Data(Effect::DealDamage { .. })));
        let mut clauses = self.body(ability.body());
        self.this_is_it = false;
        match clauses.first_mut() {
            Some(first) => *first = format!("{lead}, {}", super::words::uncapitalized(first)),
            None => clauses.push(lead),
        }
        if ability.is_once_each_turn() {
            clauses.push("This ability triggers only once each turn".to_owned());
        }
        clauses
    }

    /// The whole of an ability that a keyword names, as its keyword: "Crew 5", "Cycling
    /// {3}", "Dredge 3" ([CR 702.122a](https://yawgatog.com/resources/magic-rules/#R702122a),
    /// [CR 702.29a](https://yawgatog.com/resources/magic-rules/#R70229a),
    /// [CR 702.52a](https://yawgatog.com/resources/magic-rules/#R70252a)).
    /// Protection a permanent's own static ability gives it, as its keyword (CR 702.16a):
    /// "Protection is a static ability, written “Protection from [quality].”"
    fn protection_line(&self, ability: &Ability) -> Option<String> {
        let Some(LayerSpec {
            affected: Objects::This,
            condition: None,
            modifications: [Modification::AddProtection(from)],
        }) = ability.layer()
        else {
            return None;
        };
        (ability.kind() == AbilityKind::Static)
            .then(|| capitalized(&protection(*from, &self.words)))
    }

    /// A companion's condition: "each permanent card in your starting deck has mana value 2
    /// or less". What every card must pass is said after "has" when it is only words after
    /// the noun ("card with mana value 2 or less"), and as "is a [noun]" otherwise.
    fn deck_condition(&mut self, condition: &crate::DeckCondition) -> String {
        let kind = Kind::Card(None);
        let each = self.noun(condition.each, kind).singular(kind);
        let has = self.noun(condition.has, kind).singular(kind);
        let has = match has.strip_prefix("card with ") {
            Some(rest) => format!("has {rest}"),
            None => format!("is {}", with_article(&has)),
        };
        format!("each {each} in your starting deck {has}")
    }

    /// What a static ability's continuous effect does to its affected objects
    /// ([CR 611.3](https://yawgatog.com/resources/magic-rules/#R6113)).
    pub(super) fn layered(&mut self, layer: &LayerSpec) -> String {
        let (mut who, plural) = if let Objects::Other(&Objects::All {
            zone: Zone::Battlefield,
            filter,
        }) = layer.affected
            && super::references::mentions_owner(filter)
        {
            (self.counted_objects(layer.affected), true)
        } else if layer.affected == crate::effect::build::permanents(crate::effect::build::land())
            && let [Modification::AddSubtypeWord(word)] = layer.modifications
            && word.read(&self.words).card_type() == crate::Types::LAND
        {
            ("each land".to_owned(), false)
        } else if let Objects::Everywhere(filter) = layer.affected
            && let Some(zone) = super::filters::zone_of(filter)
            && matches!(layer.modifications, [Modification::GrantRetrace])
        {
            // A retrace grant says its cards in the plural, as Six's "nonland permanent cards
            // in your graveyard have retrace" and Wrenn and Six's emblem's "Instant and
            // sorcery cards in your hand have retrace" do.
            let card = Kind::Card(Some(zone));
            (self.noun(filter, card).plural(card), true)
        } else {
            (self.objects(layer.affected), self.is_plural(layer.affected))
        };
        // A permanent set that names its controller omits "all". Setting the types of
        // nonbasic lands also uses the bare plural, as in "Nonbasic lands are Mountains."
        if let Objects::All {
            zone: Zone::Battlefield,
            filter,
        } = layer.affected
            && (super::references::mentions_owner(filter)
                || (filter == crate::phrases::nonbasic_land()
                    && matches!(layer.modifications, [Modification::SetLandTypeWords(_)])))
            && let Some(rest) = who.strip_prefix("all ")
        {
            who = rest.to_owned();
        }
        let mut clauses = Vec::new();
        let mut predicates = Vec::<String>::new();
        let mut after_keywords = false;
        for &modification in layer.modifications {
            if self.said_by_keyword_grant(modification, layer.modifications) {
                continue;
            }
            // "has haste and ward {1}": a granted ability directly after the keywords the same
            // static ability adds joins their list instead of repeating the verb.
            if let (Modification::Grant(ix), true) = (modification, after_keywords) {
                let granted = self.granted(ix);
                if let Some(last) = predicates.last_mut() {
                    last.push_str(" and ");
                    last.push_str(&granted);
                    after_keywords = false;
                    continue;
                }
            }
            after_keywords = matches!(modification, Modification::AddKeywords(_));
            match self.layered_part(modification, &who, plural) {
                Part::Clause(clause) => clauses.push(clause),
                Part::Predicate(predicate) => predicates.push(predicate),
            }
        }
        if !predicates.is_empty() {
            clauses.push(format!("{who} {}", list(&predicates, "and")));
        }
        list(&clauses, "and")
    }

    /// One part of a static ability's continuous effect, said of `who`.
    fn layered_part(&mut self, modification: Modification, who: &str, plural: bool) -> Part {
        let verb =
            |single: &'static str, several: &'static str| if plural { several } else { single };
        let (has, is) = (verb("has", "have"), verb("is", "are"));
        Part::Predicate(match modification {
            Modification::Control => return Part::Clause(format!("you control {who}")),
            Modification::SetPower(amount) => {
                return Part::Clause(format!(
                    "{} power is equal to {}",
                    possessive(who),
                    self.amount(*amount)
                ));
            }
            Modification::SetPt(power, toughness) => {
                // "Its toughness is equal to that number plus 1": a toughness said from the
                // power names it as "that number".
                let toughness = if let Amount::Plus(n, of) = *toughness
                    && of == power
                {
                    format!("that number plus {n}")
                } else {
                    self.amount(*toughness)
                };
                return Part::Clause(format!(
                    "{} power is equal to {} and its toughness is equal to {toughness}",
                    possessive(who),
                    self.amount(*power)
                ));
            }
            Modification::AddTypes(set) => {
                format!("{is} {} in addition to its other types", a_types(set))
            }
            Modification::RemoveTypes(set) => format!("{is}n't {}", a_types(set)),
            Modification::AddSupertypes(set) => {
                format!("{is} {}", super::words::supertypes(set).join(" "))
            }
            Modification::SetTypes(set) => {
                format!("{is} {} and loses all other card types", a_types(set))
            }
            Modification::AddSubtypeWord(word) => {
                let subtype = word.read(&self.words);
                format!(
                    "{is} {} in addition to its other {}",
                    with_article(subtype.name()),
                    other_types(subtype)
                )
            }
            Modification::SetSubtypeWord(word) => {
                format!("{is} {}", with_article(word.read(&self.words).name()))
            }
            Modification::SetLandTypeWords(set) => {
                format!("{is} {}", land_types(set.read(&self.words), plural))
            }
            Modification::AddKeywords(set) => format!("{has} {}", list(&keywords(set), "and")),
            Modification::AddProtection(from) => {
                format!("{has} {}", protection(from, &self.words))
            }
            Modification::Grant(ix) => format!("{has} {}", self.granted(ix)),
            Modification::GrantEscape => format!(
                "{has} escape. The escape cost is equal to the card's mana cost plus {}",
                list(&self.cost_actions(Cost::of_parts(&ESCAPE_EXILES)), "and")
            ),
            // "Nonland permanent cards in your graveyard have retrace", as Six says.
            Modification::GrantRetrace => format!("{has} retrace"),
            Modification::Lend(lent) => format!("{has} {}", self.lent(lent)),
            // "Creatures you control are every creature type", as Maskwood Nexus says.
            Modification::AddEveryCreatureType => format!("{is} every creature type"),
            Modification::ModifyPt(power, toughness) => {
                format!("{} {}", verb("gets", "get"), pt_change(power, toughness))
            }
            Modification::ModifyPtBy(power, toughness) => {
                format!("{} {}", verb("gets", "get"), self.pt_by(*power, *toughness))
            }
            Modification::LoseAllAbilities => format!("{} all abilities", verb("loses", "lose")),
            Modification::LoseAbility(ix) => {
                format!("{} {}", verb("loses", "lose"), self.own_ability(ix))
            }
            Modification::SetColorWords(set) => {
                format!("{is} {}", list(&colors(set.read(&self.words)), "and"))
            }
            Modification::AddColorWords(set) => format!(
                "{is} {} in addition to its other colors",
                list(&colors(set.read(&self.words)), "and")
            ),
            Modification::AddChosenColor => super::modify::chosen_color(is, plural),
            Modification::SetBasePt(power, toughness) => {
                format!("{has} {}", self.base_pt(*power, *toughness))
            }
            Modification::SwitchPt => {
                format!(
                    "{has} {} power and toughness switched",
                    verb("its", "their")
                )
            }
        })
    }

    /// "All activated abilities of all creature cards exiled with this artifact" or "all
    /// activated abilities of all creature cards in all graveyards" ([`crate::Modification::Lend`]).
    pub(super) fn lent(&mut self, lent: &crate::Lent) -> String {
        let which = match lent.which {
            crate::Lends::Activated => "all activated abilities",
        };
        let kind = Kind::Card(None);
        match lent.from {
            crate::LentFrom::ExiledWithThis(filter) => {
                let cards = self.noun(filter, kind).plural(kind);
                format!("{which} of all {cards} exiled with {}", self.this)
            }
            crate::LentFrom::Graveyards(filter) => {
                let cards = self.noun(filter, kind).plural(kind);
                format!("{which} of all {cards} in all graveyards")
            }
        }
    }

    /// "Base power and toughness 1/1", or the amounts in words when either is not a number
    /// ([CR 613.4b](https://yawgatog.com/resources/magic-rules/#R6134b)).
    pub(super) fn base_pt(&mut self, power: Amount, toughness: Amount) -> String {
        match (power, toughness) {
            (Amount::Fixed(p), Amount::Fixed(t)) => format!("base power and toughness {p}/{t}"),
            (p, t) if p == t => format!(
                "base power and base toughness each equal to {}",
                self.amount(p)
            ),
            (p, t) => format!(
                "base power {} and base toughness {}",
                self.amount(p),
                self.amount(t)
            ),
        }
    }

    /// The ability at `ix` of the face being rendered, in quotation marks, as "loses" names
    /// it.
    pub(super) fn own_ability(&mut self, ix: crate::AbilityIx) -> String {
        match self.face.and_then(|face| face.abilities.get(ix.index())) {
            Some(ability) => match self.keyword_line(ability, false) {
                Some(keyword) => super::words::uncapitalized(&keyword),
                None => match self.enchant(ability) {
                    Some(enchant) => format!("\"{}\"", super::words::uncapitalized(&enchant)),
                    None => "that ability".to_owned(),
                },
            },
            None => "[an ability]".to_owned(),
        }
    }

    /// An ability a continuous effect grants: a keyword as its keyword ("crew 5"), any
    /// other in quotation marks.
    pub(super) fn granted(&mut self, ix: GrantIx) -> String {
        let Some(ability) = self.face.and_then(|face| face.grants.get(ix.index())) else {
            return "[granted ability]".to_owned();
        };
        self.quoted(ability)
    }

    /// An ability another object has, as a granted ability or a token's ability is written: a
    /// keyword as it is, anything else in quotation marks.
    pub(super) fn quoted(&mut self, ability: &Ability) -> String {
        if let Some(text) = self.designation_paragraph(ability) {
            return text;
        }
        if let Some(keyword) = self.keyword_line(ability, false) {
            // A keyword whose cost follows a dash is a sentence of its own, quoted as
            // written: have "Ward—Pay 2 life."
            if keyword.ends_with('.') && keyword.contains('\u{2014}') {
                return format!("\"{keyword}\"");
            }
            return super::words::uncapitalized(&keyword);
        }
        let saved = (
            self.targets,
            std::mem::take(&mut self.mentioned),
            self.trigger,
            self.ability,
        );
        let text = self.paragraph(ability);
        (self.targets, self.mentioned, self.trigger, self.ability) = saved;
        format!("\"{text}\"")
    }
}

/// Clauses as sentences: each capitalized and closed, joined by spaces.
/// The keyword an activation limit is written with before the cost, as "Boast — {1}: ...".
fn limit_keyword(limit: crate::Limit) -> &'static str {
    match limit {
        crate::Limit::Boast => "Boast — ",
        crate::Limit::Exhaust => "Exhaust — ",
        crate::Limit::PowerUp => "Power-up — ",
        crate::Limit::None | crate::Limit::OnceEachTurn => "",
    }
}

pub(super) fn sentences(clauses: &[String]) -> String {
    clauses
        .iter()
        .map(|clause| sentence(clause))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Card types with their article: "an artifact creature".
/// One part of a static ability's continuous effect as words: a whole clause, or what is
/// said of the permanents it affects, which several parts share one subject for.
enum Part {
    Clause(String),
    Predicate(String),
}

pub(super) fn a_types(set: crate::Types) -> String {
    with_article(&types(set).join(" "))
}

/// "Its" for "it", or the phrase with "'s".
pub(super) fn possessive(who: &str) -> String {
    if who == "it" {
        "its".to_owned()
    } else {
        format!("{who}'s")
    }
}

/// Whether an ability is part of a keyword that a casting option names, whose line says
/// it: the impending ability's "isn't a creature" and its countdown, offspring's copy, and
/// evoke's sacrifice, modular's dies trigger, which its replacement's line says, and
/// reconfigure's second ability, which its first's line says
/// ([CR 702.176a](https://yawgatog.com/resources/magic-rules/#R702176a),
/// [CR 702.175a](https://yawgatog.com/resources/magic-rules/#R702175a),
/// [CR 702.74a](https://yawgatog.com/resources/magic-rules/#R70274a)).
pub(super) fn part_of_keyword(ability: &Ability) -> bool {
    let keyword = |condition: &Condition| {
        condition.any(&|c| {
            matches!(
                c,
                Condition::Paid(
                    CastingKind::Impending
                        | CastingKind::Offspring
                        | CastingKind::Evoke
                        | CastingKind::Dash
                        | CastingKind::Blitz
                )
            )
        })
    };
    ability.is_replicate()
        || ability.gift().is_some_and(|(_, permanent)| permanent)
        || ability.is_modular_dies()
        || ability.is_reconfigure_unattach()
        || ability.self_cast_using().is_some()
        || ability.condition().is_some_and(keyword)
        || ability
            .layer()
            .and_then(|layer| layer.condition.as_ref())
            .is_some_and(keyword)
}

/// What a subtype is added to: "its other land types" for a land type, "its other types"
/// for any other.
pub(super) fn other_types(subtype: crate::Subtype) -> &'static str {
    if subtype.card_type() == crate::Types::LAND {
        "land types"
    } else {
        "types"
    }
}

/// Basic land types as a land becomes them: "a Mountain", or "Mountains" for several lands.
pub(super) fn land_types(set: crate::BasicLandTypes, plural: bool) -> String {
    let names: Vec<String> = set
        .subtypes()
        .map(|subtype| match (plural, subtype.name()) {
            (false, name) => with_article(name),
            (true, name) if name.ends_with('s') => name.to_owned(),
            (true, name) => format!("{name}s"),
        })
        .collect();
    list(&names, "and")
}
