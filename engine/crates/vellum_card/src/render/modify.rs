//! The template of a resolving spell's or ability's continuous effect ([`Effect::Modify`]):
//! "it gains first strike", "gain control of target artifact", "target artifact or creature
//! loses all abilities and becomes a green Elk creature with base power and toughness 3/3".
//!
//! [`Effect::Modify`]: crate::Effect::Modify

use super::Ctx;
use super::abilities::{a_types, land_types, other_types, possessive};
use super::filters::{Kind, zone_name};
use super::references::mentions_owner;
use super::words::{
    colors, keywords, list, number, plural, protection, pt_change, types, with_article,
};
use crate::characteristics::Types;
use crate::continuous::Modification;
use crate::effect::Amount;
use crate::effect::{Objects, Players};
use crate::ids::Zone;

/// One part of the effect in words: a whole clause, or what the objects do, said after them.
enum Said {
    Clause(String),
    Predicate(String),
}

impl Ctx {
    /// The change of a [`Modification::ModifyPtBy`] after "gets": "+1/+1 for each artifact
    /// you control", "+1/+1 for each creature in your party", "+2/+2 for each Aura attached to it", "+X/+X", or "+X/+X, where X is
    /// [amount]".
    pub(super) fn pt_by(&mut self, power: Amount, toughness: Amount) -> String {
        let scaled_count = |amount: Amount| {
            let (n, amount) = if let Amount::Times(n, of) = amount {
                (n, *of)
            } else {
                (1, amount)
            };
            if let Amount::DividedBy {
                of: Amount::Count(objects),
                by,
            } = amount
            {
                Some((n, **objects, by))
            } else {
                None
            }
        };
        if let Some((n, objects, by)) = scaled_count(power)
            && let Some(toughness) = if power == toughness {
                Some(n)
            } else if let Amount::Fixed(0) = toughness {
                Some(0)
            } else {
                scaled_count(toughness).and_then(|(m, other, divisor)| {
                    (objects == other && by == divisor).then_some(m)
                })
            }
            && let Some(group) = self.counted_group(objects, by)
        {
            return format!("+{n}/+{toughness} for every {group}");
        }
        if let Amount::Fixed(toughness) = toughness
            && !matches!(power, Amount::Fixed(_))
        {
            let pt = format!("+X/{toughness:+}");
            return if power == Amount::X {
                pt
            } else {
                format!("{pt}, where X is {}", self.amount(power))
            };
        }
        if power != toughness {
            return format!(
                "+X/+Y, where X is {} and Y is {}",
                self.amount(power),
                self.amount(toughness)
            );
        }
        if let Amount::Count(objects) = power {
            return format!("+1/+1 for each {}", self.one_of_counted(*objects));
        }
        if let Amount::Counters(objects, kind) = power {
            return format!(
                "+1/+1 for each {} counter on {}",
                kind.name(),
                self.objects(objects)
            );
        }
        if let Amount::Times(n, Amount::Count(objects)) = power {
            return format!("+{n}/+{n} for each {}", self.one_of_counted(**objects));
        }
        if let Amount::Party(players) = power {
            return format!(
                "+1/+1 for each creature in {} party",
                self.possessive(players)
            );
        }
        if power == Amount::X {
            return "+X/+X".to_owned();
        }
        format!("+X/+X, where X is {}", self.amount(power))
    }

    /// A group of objects counted in one increment, such as "seven cards in your graveyard".
    fn counted_group(&mut self, objects: Objects, size: u8) -> Option<String> {
        if !matches!(objects, Objects::InZoneOf { .. } | Objects::All { .. }) {
            return None;
        }
        if size != 1 {
            return Some(format!(
                "{} {}",
                number(size),
                self.counted_objects(objects)
            ));
        }
        if let Objects::All { zone, filter } = objects
            && matches!(zone, Zone::Library | Zone::Hand | Zone::Graveyard)
            && !mentions_owner(filter)
        {
            return Some(format!(
                "one {} in all {}",
                self.one_of_counted(objects),
                plural(zone_name(zone))
            ));
        }
        Some(format!("one {}", self.one_of_counted(objects)))
    }

    /// Sets base stats and adds a creature type to each member of a battlefield group.
    pub(super) fn set_base_pt_and_add_creature_type(
        &mut self,
        objects: Objects,
        modifications: &[Modification],
    ) -> Option<String> {
        let Objects::All {
            zone: Zone::Battlefield,
            filter,
        } = objects
        else {
            return None;
        };
        let [
            Modification::SetBasePt(power, toughness),
            Modification::AddSubtypeWord(word),
        ] = modifications
        else {
            return None;
        };
        let subtype = word.read(&self.words);
        if !subtype.card_type().contains(Types::CREATURE) {
            return None;
        }
        let kind = Kind::Permanent;
        let creature = self.noun(filter, kind).every(kind, false);
        let base = self.base_pt(**power, **toughness);
        let subtype = with_article(subtype.name());
        self.plural = true;
        Some(format!(
            "until end of turn, each {creature} has {base} and becomes {subtype} in addition to its other creature types"
        ))
    }

    /// What a resolving spell's continuous effect does, its parts in one sentence with its
    /// subject once ([CR 611.2a](https://yawgatog.com/resources/magic-rules/#R6112a)).
    pub(super) fn modify(&mut self, objects: Objects, modifications: &[Modification]) -> String {
        // A group gaining keywords and a bonus based on its own size names the group twice.
        if let [
            Modification::AddKeywords(gained),
            Modification::ModifyPtBy(power, toughness),
        ] = modifications
            && power == toughness
            && let Amount::Count(counted) = **power
            && objects == *counted
            && matches!(
                objects,
                Objects::All {
                    zone: Zone::Battlefield,
                    ..
                }
            )
        {
            let group = self.counted_objects(objects);
            let gained = list(&keywords(*gained), "and");
            self.plural = true;
            return format!(
                "{group} gain {gained} and get +X/+X, where X is the number of {group}"
            );
        }
        // "Gain control of target artifact" names its objects once, after the player: naming
        // them first as a subject would make the clause say "it".
        if let [Modification::Control] = modifications {
            return self.clause(Players::You, ("gain", "gains"), |c| {
                format!("control of {}", c.objects(objects))
            });
        }
        let plural = self.is_plural(objects);
        let mut who = self.objects(objects);
        // A permanent set that names its controller omits "all", as a static ability's does:
        // "Creatures you control get +1/+1 until end of turn."
        if let Objects::All {
            zone: Zone::Battlefield,
            filter,
        } = objects
            && super::references::mentions_owner(filter)
            && let Some(rest) = who.strip_prefix("all ")
        {
            who = rest.to_owned();
        }
        let becoming = becomes_one_thing(modifications);
        let mut clauses = Vec::new();
        let mut predicates = Vec::new();
        let mut said_becoming = false;
        for &modification in modifications {
            if self.said_by_keyword_grant(modification, modifications) {
                continue;
            }
            if becoming && part_of_becoming(modification) {
                if !said_becoming {
                    predicates.push(self.becomes(modifications, plural));
                    said_becoming = true;
                }
                continue;
            }
            match self.part(objects, modification, &who, plural) {
                Said::Clause(clause) => clauses.push(clause),
                Said::Predicate(predicate) => predicates.push(predicate),
            }
        }
        if !predicates.is_empty() {
            // "Up to two target creatures each get +1/+0": what several targets get, each
            // gets.
            let each = if let Objects::Target(n) = objects
                && self.target_is_plural(n)
            {
                " each"
            } else {
                ""
            };
            clauses.insert(0, format!("{who}{each} {}", list(&predicates, "and")));
        }
        self.plural = plural;
        list(&clauses, "and")
    }

    /// A land that becomes a creature with a fixed power and toughness, as Mutavault says it:
    /// "this land becomes a 2/2 creature with all creature types". The caller adds "It's still
    /// a land", which is true because the types are added to the land's own
    /// ([CR 205.1b](https://yawgatog.com/resources/magic-rules/#R2051b)): "these effects also
    /// allow the object to retain all of its prior card types and subtypes." `None` for any
    /// other effect.
    pub(super) fn animate_land(
        &mut self,
        objects: Objects,
        modifications: &[Modification],
    ) -> Option<String> {
        let is_land = objects == Objects::This
            && self
                .face
                .is_some_and(|face| face.types.contains(Types::LAND));
        let mut creature = None;
        let mut base = None;
        let mut all_types = false;
        for &modification in modifications {
            match modification {
                Modification::AddTypes(set) if creature.is_none() => creature = Some(set),
                Modification::SetBasePt(Amount::Fixed(p), Amount::Fixed(t)) if base.is_none() => {
                    base = Some((*p, *t));
                }
                Modification::AddEveryCreatureType if !all_types => all_types = true,
                Modification::Control
                | Modification::AddTypes(_)
                | Modification::AddSupertypes(_)
                | Modification::RemoveTypes(_)
                | Modification::SetTypes(_)
                | Modification::AddSubtypeWord(_)
                | Modification::SetSubtypeWord(_)
                | Modification::SetLandTypeWords(_)
                | Modification::AddKeywords(_)
                | Modification::Grant(_)
                | Modification::SetPower(_)
                | Modification::SetPt(..)
                | Modification::ModifyPt(..)
                | Modification::ModifyPtBy(..)
                | Modification::LoseAllAbilities
                | Modification::LoseAbility(_)
                | Modification::SetColorWords(_)
                | Modification::AddColorWords(_)
                | Modification::AddChosenColor
                | Modification::SetBasePt(..)
                | Modification::SwitchPt
                | Modification::AddProtection(_)
                | Modification::GrantEscape
                | Modification::GrantRetrace
                | Modification::Lend(_)
                | Modification::AddEveryCreatureType => return None,
            }
        }
        let (creature, (power, toughness)) = creature.zip(base)?;
        if !is_land {
            return None;
        }
        let who = self.objects(objects);
        let mut text = format!(
            "{who} becomes {}",
            with_article(&format!(
                "{power}/{toughness} {}",
                types(creature).join(" ")
            ))
        );
        if all_types {
            text.push_str(" with all creature types");
        }
        Some(text)
    }

    /// "Becomes a green Elk creature with base power and toughness 3/3": the type, color,
    /// subtype and base power and toughness parts of one effect said together, as a card
    /// says them ([CR 205.1a](https://yawgatog.com/resources/magic-rules/#R2051a)): "the new
    /// card type(s) replaces any existing card types".
    fn becomes(&mut self, modifications: &[Modification], plural: bool) -> String {
        let mut words = Vec::new();
        let mut base = None;
        for &modification in modifications {
            match modification {
                Modification::SetColorWords(set) => {
                    words.push(list(&colors(set.read(&self.words)), "and"));
                }
                Modification::SetSubtypeWord(word) => {
                    words.push(word.read(&self.words).name().to_owned());
                }
                Modification::SetBasePt(power, toughness) => base = Some((*power, *toughness)),
                Modification::Control
                | Modification::AddTypes(_)
                | Modification::AddSupertypes(_)
                | Modification::RemoveTypes(_)
                | Modification::SetTypes(_)
                | Modification::AddSubtypeWord(_)
                | Modification::SetLandTypeWords(_)
                | Modification::AddKeywords(_)
                | Modification::Grant(_)
                | Modification::SetPower(_)
                | Modification::SetPt(..)
                | Modification::ModifyPt(..)
                | Modification::ModifyPtBy(..)
                | Modification::LoseAllAbilities
                | Modification::LoseAbility(_)
                | Modification::AddColorWords(_)
                | Modification::AddChosenColor
                | Modification::SwitchPt
                | Modification::AddProtection(_)
                | Modification::GrantEscape
                | Modification::GrantRetrace
                | Modification::AddEveryCreatureType
                | Modification::Lend(_) => {}
            }
        }
        for &modification in modifications {
            if let Modification::SetTypes(set) = modification {
                words.push(types(set).join(" "));
            }
        }
        let verb = if plural { "become" } else { "becomes" };
        let mut text = format!("{verb} {}", with_article(&words.join(" ")));
        if let Some((power, toughness)) = base {
            text = format!("{text} with {}", self.base_pt(power, toughness));
        }
        text
    }

    /// One part of the effect, said of `who`.
    #[allow(clippy::too_many_lines)] // One exhaustive match, a phrase per modification.
    fn part(
        &mut self,
        objects: Objects,
        modification: Modification,
        who: &str,
        plural: bool,
    ) -> Said {
        let verb =
            |single: &'static str, several: &'static str| if plural { several } else { single };
        Said::Predicate(match modification {
            Modification::Control => {
                return Said::Clause(self.clause(Players::You, ("gain", "gains"), |c| {
                    format!("control of {}", c.objects(objects))
                }));
            }
            Modification::SetPower(amount) => {
                return Said::Clause(format!(
                    "{} power becomes {}",
                    possessive(who),
                    self.amount(*amount)
                ));
            }
            Modification::SetPt(power, toughness) => {
                return Said::Clause(format!(
                    "{} power becomes {} and its toughness becomes {}",
                    possessive(who),
                    self.amount(*power),
                    self.amount(*toughness)
                ));
            }
            Modification::SwitchPt => {
                return Said::Clause(format!("switch {} power and toughness", possessive(who)));
            }
            Modification::AddTypes(set) => add_card_types(set, plural),
            // "It's legendary", as In Bolas's Clutches says.
            Modification::AddSupertypes(set) => {
                let set = super::words::supertypes(set).join(" ");
                format!("{} {set}", verb("is", "are"))
            }
            Modification::RemoveTypes(set) => {
                format!("{} {}", verb("stops being", "stop being"), a_types(set))
            }
            Modification::SetTypes(set) => format!(
                "{} {} and {} all other card types",
                verb("becomes", "become"),
                a_types(set),
                verb("loses", "lose")
            ),
            Modification::AddSubtypeWord(word) => {
                let subtype = word.read(&self.words);
                format!(
                    "{} {} in addition to its other {}",
                    verb("becomes", "become"),
                    with_article(subtype.name()),
                    other_types(subtype)
                )
            }
            Modification::SetLandTypeWords(set) => format!(
                "{} {}",
                verb("becomes", "become"),
                land_types(set.read(&self.words), plural)
            ),
            Modification::SetSubtypeWord(word) => {
                format!(
                    "{} {}",
                    verb("becomes", "become"),
                    with_article(word.read(&self.words).name())
                )
            }
            Modification::AddKeywords(set) => {
                format!("{} {}", verb("gains", "gain"), list(&keywords(set), "and"))
            }
            Modification::AddProtection(from) => {
                format!(
                    "{} {}",
                    verb("gains", "gain"),
                    protection(from, &self.words)
                )
            }
            Modification::Grant(ix) => format!("{} {}", verb("gains", "gain"), self.granted(ix)),
            Modification::GrantEscape
            | Modification::GrantRetrace
            | Modification::AddEveryCreatureType => {
                format!("{} {}", verb("gains", "gain"), gained(modification))
            }
            Modification::Lend(lent) => format!("{} {}", verb("has", "have"), self.lent(lent)),
            Modification::ModifyPt(p, t) => format!("{} {}", verb("gets", "get"), pt_change(p, t)),
            Modification::ModifyPtBy(p, t) => {
                format!("{} {}", verb("gets", "get"), self.pt_by(*p, *t))
            }
            Modification::LoseAllAbilities => format!("{} all abilities", verb("loses", "lose")),
            Modification::LoseAbility(ix) => {
                format!("{} {}", verb("loses", "lose"), self.own_ability(ix))
            }
            Modification::SetColorWords(set) => {
                format!(
                    "{} {}",
                    verb("becomes", "become"),
                    list(&colors(set.read(&self.words)), "and")
                )
            }
            Modification::AddColorWords(set) => format!(
                "{} {} in addition to its other colors",
                verb("becomes", "become"),
                list(&colors(set.read(&self.words)), "and")
            ),
            Modification::AddChosenColor => chosen_color(verb("becomes", "become"), plural),
            Modification::SetBasePt(power, toughness) => {
                format!(
                    "{} {}",
                    verb("has", "have"),
                    self.base_pt(*power, *toughness)
                )
            }
        })
    }
}

/// What a part that gains something with no value of its own gains: "gains escape", "gains
/// retrace", or "gain all creature types" as Mirror Entity says.
fn gained(modification: Modification) -> &'static str {
    if let Modification::AddEveryCreatureType = modification {
        "all creature types"
    } else if let Modification::GrantRetrace = modification {
        "retrace"
    } else {
        "escape"
    }
}

/// Adding card types keeps the object's existing types.
fn add_card_types(set: Types, plural: bool) -> String {
    let (verb, possessive) = if plural {
        ("become", "their")
    } else {
        ("becomes", "its")
    };
    format!(
        "{verb} {} in addition to {possessive} other types",
        a_types(set)
    )
}

/// Whether the effect sets the card types and something more that a card says in the same
/// words, "becomes a green Elk creature with base power and toughness 3/3".
fn becomes_one_thing(modifications: &[Modification]) -> bool {
    modifications
        .iter()
        .any(|m| matches!(m, Modification::SetTypes(_)))
        && modifications
            .iter()
            .filter(|&&m| part_of_becoming(m))
            .count()
            > 1
}

/// Whether a part is said in "becomes a [colors] [subtype] [types] with base power and
/// toughness [P/T]".
fn part_of_becoming(modification: Modification) -> bool {
    matches!(
        modification,
        Modification::SetTypes(_)
            | Modification::SetColorWords(_)
            | Modification::SetSubtypeWord(_)
            | Modification::SetBasePt(..)
    )
}

/// "Is the chosen color in addition to its other colors", with `verb` for "is" and the
/// possessive for one object or several.
pub(super) fn chosen_color(verb: &str, plural: bool) -> String {
    let its = if plural { "their" } else { "its" };
    format!("{verb} the chosen color in addition to {its} other colors")
}
