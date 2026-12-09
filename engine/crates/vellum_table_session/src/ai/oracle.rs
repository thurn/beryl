//! Reads whole clauses from printed Oracle text. Unrecognized clauses never become actions.

use vellum_card_store::{Face, Record, facts};
use vellum_table::helpers::{card_record, printed_face};
use vellum_table::state::{Face as TableFace, Object};

use super::mana::Cost;

pub(super) struct Printed {
    record: Record,
    face: TableFace,
    rules: String,
}

impl Printed {
    pub(super) fn new(object: &Object) -> Option<Self> {
        let record = card_record(&object.card)?;
        let face = object.face;
        let rules = visible_text(
            printed_face(&record, face)?
                .oracle_text
                .as_deref()
                .unwrap_or_default(),
        );
        Some(Self {
            record,
            face,
            rules,
        })
    }

    pub(super) fn face(&self) -> &Face {
        printed_face(&self.record, self.face).expect("printed face checked on creation")
    }

    pub(super) fn lines(&self) -> impl Iterator<Item = &str> {
        self.rules
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
    }

    pub(super) fn has(&self, keyword: &str) -> bool {
        facts::printed_keywords(&self.record, self.face())
            .into_iter()
            .any(|each| each.eq_ignore_ascii_case(keyword))
    }

    pub(super) fn is_land(&self) -> bool {
        facts::is_land_type_line(&self.face().type_line)
    }

    pub(super) fn enters_tapped(&self) -> bool {
        facts::enters_tapped(self.face())
            || self.lines().any(|line| {
                line.contains("enters tapped") || line.contains("enters the battlefield tapped")
            })
    }

    pub(super) fn land_allowed(&self) -> bool {
        self.face == TableFace::Front
            && self.is_land()
            && !self.requires_choice()
            && !self.lines().any(|line| {
                self.entry_trigger(line).is_some_and(|effect| {
                    effect.contains("target")
                        || effect.contains("choose")
                        || effect.contains("sacrifice")
                })
            })
    }

    pub(super) fn spell(&self) -> Option<Spell> {
        if self.face != TableFace::Front
            || self.record.faces.len() != 1
            || self.is_land()
            || facts::is_attachment_type_line(&self.face().type_line)
            || self.requires_choice()
            || self.has("Bestow")
            || self.has("Mutate")
        {
            return None;
        }
        let cost = Cost::parse(self.face().mana_cost.as_deref()?)?;
        let permanent = facts::is_permanent_type_line(&self.face().type_line);
        let name = self.face().name.to_lowercase();
        let effect = if permanent {
            self.permanent_effect(&name)?
        } else {
            let mut lines = self.lines();
            let effect = Effect::parse(lines.next()?, &name)?;
            if lines.next().is_some() {
                return None;
            }
            effect
        };
        Some(Spell {
            cost,
            permanent,
            effect,
        })
    }

    fn permanent_effect(&self, name: &str) -> Option<Effect> {
        let mut effect = Effect::None;
        for line in self.lines() {
            if let Some(clause) = self.entry_trigger(line) {
                if clause.starts_with("you may ")
                    && !clause.contains("target")
                    && clause
                        .strip_suffix('.')
                        .is_some_and(|clause| !clause.contains('.'))
                {
                    continue;
                }
                if effect != Effect::None {
                    return None;
                }
                effect = Effect::parse(clause, name)?;
            } else if line.starts_with("when")
                && line.contains("enters")
                && (line.contains("target") || line.contains("choose"))
            {
                return None;
            }
        }
        Some(effect)
    }

    fn entry_trigger<'a>(&self, line: &'a str) -> Option<&'a str> {
        self.entry_clause(line.strip_prefix("when ")?)
    }

    fn entry_clause<'a>(&self, line: &'a str) -> Option<&'a str> {
        line.match_indices(" enters").find_map(|(index, matched)| {
            if !self.is_self(&line[..index]) {
                return None;
            }
            let effect = &line[index + matched.len()..];
            let effect = effect.strip_prefix(" the battlefield").unwrap_or(effect);
            effect.strip_prefix(", ")
        })
    }

    fn is_self(&self, words: &str) -> bool {
        let name = self.face().name.to_lowercase();
        is_this_card(words)
            || words == name
            || name
                .split_once(", ")
                .is_some_and(|(short, _)| words == short)
    }

    fn requires_choice(&self) -> bool {
        self.lines().any(|line| {
            [
                "as an additional cost to cast",
                "as an additional cost to play",
                "to cast this spell,",
                "cast this spell only",
                "can't cast this spell",
                "you may cast this spell only",
                "you can cast this spell only",
                "cast this spell during",
                "cast this spell before",
                "cast this spell after",
                "spend only",
                "play this land only",
                "as you cast this spell",
                "as you play this",
                "when you cast this spell",
                "you may have this",
                "you may have it enter",
            ]
            .iter()
            .any(|phrase| line.contains(phrase))
                || line
                    .strip_prefix("as ")
                    .and_then(|line| self.entry_clause(line))
                    .is_some_and(|clause| {
                        // Declining an optional way to enter untapped is enough to
                        // play this land. Other choices need the player.
                        !self.is_land() || !self.enters_tapped() || !clause.starts_with("you may ")
                    })
                || line.contains(" enters the battlefield as a copy")
                || line.contains(" enters as a copy")
        })
    }

    pub(super) fn block_restricted(&self, attacking: bool) -> bool {
        let unsupported = if attacking {
            ["Menace", "Fear", "Intimidate", "Skulk", "Flanking"]
                .iter()
                .any(|keyword| self.has(keyword))
        } else {
            false
        };
        let phrases: &[_] = if attacking {
            &[
                "can't be blocked",
                "can be blocked",
                "must be blocked",
                "blocks it if able",
            ]
        } else {
            &[
                "can't block",
                "can block",
                "blocks only",
                "block each combat",
            ]
        };
        unsupported
            || ["Shadow", "Horsemanship", "Protection"]
                .iter()
                .any(|keyword| self.has(keyword))
            || self
                .lines()
                .any(|line| phrases.iter().any(|restriction| line.contains(restriction)))
    }

    pub(super) fn attack_restricted(&self) -> bool {
        self.has("Defender")
            || self.lines().any(|line| {
                ["can't attack", "can attack only", "attacks only"]
                    .iter()
                    .any(|restriction| line.contains(restriction))
            })
    }
}

fn is_this_card(words: &str) -> bool {
    matches!(
        words,
        "this"
            | "this spell"
            | "this card"
            | "this land"
            | "this creature"
            | "this artifact"
            | "this enchantment"
            | "this permanent"
            | "this planeswalker"
            | "this battle"
    )
}

pub(super) struct Spell {
    pub cost: Cost,
    pub permanent: bool,
    pub effect: Effect,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Effect {
    None,
    Draw(u16),
    Damage(i32, Target),
    DestroyCreature,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    Player,
    Creature,
    Any,
    Opponent,
}

impl Effect {
    fn parse(line: &str, name: &str) -> Option<Self> {
        let clause = line.strip_suffix('.')?;
        if let Some(cards) = clause
            .strip_prefix("draw ")
            .or_else(|| clause.strip_prefix("you draw "))
        {
            let (number, noun) = cards.split_once(' ')?;
            return matches!(noun, "card" | "cards").then_some(Self::Draw(count(number)?));
        }
        if clause == "destroy target creature" {
            return Some(Self::DestroyCreature);
        }
        let (source, damage) = clause.split_once(" deals ")?;
        if !is_this_card(source)
            && source != "it"
            && source != name
            && name
                .split_once(", ")
                .is_none_or(|(short, _)| source != short)
        {
            return None;
        }
        let (number, target) = damage.split_once(" damage to ")?;
        let target = match target {
            "any target" => Target::Any,
            "target creature" => Target::Creature,
            "target player" => Target::Player,
            "target opponent" | "each opponent" => Target::Opponent,
            _ => return None,
        };
        Some(Self::Damage(i32::from(count(number)?), target))
    }
}

fn count(word: &str) -> Option<u16> {
    let number = match word {
        "a" | "one" => 1,
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        "seven" => 7,
        "eight" => 8,
        "nine" => 9,
        "ten" => 10,
        _ => word.parse().ok()?,
    };
    (number > 0).then_some(number)
}

fn visible_text(text: &str) -> String {
    let mut depth = 0_u32;
    let mut result = String::new();
    for character in text.chars() {
        match character {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => result.extend(character.to_lowercase()),
            _ => {}
        }
    }
    result
}
