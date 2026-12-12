//! Ability words, Class level bars, Case keywords, Saga chapter numerals and dungeon rooms.

use super::Ctx;
use super::abilities::sentences;
use super::words::{capitalized, keywords};
use crate::{
    Ability, Amount, Behavior, CastFace, CastTerms, Condition, Designation, Duration, Effect,
    Filter, Modification, Objects, Players, Regeneration, Room,
};

impl Ctx {
    pub(super) fn apply_designation(&mut self, ability: &Ability, text: String) -> String {
        match ability.designation() {
            Designation::Solved => format!("Solved — {text}"),
            Designation::Imprint => format!("Imprint — {text}"),
            Designation::Landfall => format!("Landfall — {text}"),
            Designation::Enrage => format!("Enrage — {text}"),
            Designation::Inspired => format!("Inspired — {text}"),
            Designation::Coven => format!("Coven — {text}"),
            Designation::Undergrowth => format!("Undergrowth — {text}"),
            Designation::Magecraft => format!("Magecraft — {text}"),
            Designation::MaxSpeed => format!("Max speed — {text}"),
            Designation::Revolt => self
                .revolt_alternative(ability)
                .unwrap_or_else(|| format!("Revolt — {text}")),
            Designation::None
            | Designation::LevelUp(_)
            | Designation::AtLevel(_)
            | Designation::ToSolve
            | Designation::Siege => text,
        }
    }

    /// A resolution threshold that revolt replaces uses a second sentence with "instead".
    fn revolt_alternative(&mut self, ability: &Ability) -> Option<String> {
        let Behavior::Data(Effect::If {
            condition: revolt @ Condition::PermanentLeftBattlefield(_),
            then:
                Effect::If {
                    condition: Condition::Is(revolt_target, Filter::ManaValueAtMost(revolt_limit)),
                    then:
                        Effect::Destroy {
                            objects: revolt_object,
                            regeneration: Regeneration::Allowed,
                        },
                    otherwise: None,
                },
            otherwise:
                Some(Effect::If {
                    condition: Condition::Is(base_target, Filter::ManaValueAtMost(base_limit)),
                    then:
                        base_effect @ Effect::Destroy {
                            objects: base_object,
                            regeneration: Regeneration::Allowed,
                        },
                    otherwise: None,
                }),
        }) = ability.body()
        else {
            return None;
        };
        if revolt_target != base_target
            || base_object != base_target
            || revolt_object != revolt_target
        {
            return None;
        }
        self.begin(ability.targets(), ability.trigger());
        let clause = self.effect(base_effect).pop()?;
        let (verb, noun) = clause.split_once(" target ")?;
        let revolt = self.condition(*revolt);
        Some(format!(
            "{} if it has mana value {base_limit} or less. Revolt — {} that {noun} if it has mana value {revolt_limit} or less instead if {revolt}.",
            capitalized(&clause),
            capitalized(verb),
        ))
    }

    pub(super) fn designation_paragraph(&mut self, ability: &Ability) -> Option<String> {
        match ability.designation() {
            Designation::LevelUp(level) => {
                Some(format!("{}: Level {level}", self.cost_text(ability.cost())))
            }
            Designation::ToSolve => {
                let condition = ability
                    .condition()
                    .expect("a Case solves under a condition");
                Some(format!(
                    "To solve — {}.",
                    capitalized(&self.condition(*condition))
                ))
            }
            Designation::None
            | Designation::AtLevel(_)
            | Designation::Solved
            | Designation::Imprint
            | Designation::Revolt
            | Designation::Landfall
            | Designation::Enrage
            | Designation::Inspired
            | Designation::Coven
            | Designation::Undergrowth
            | Designation::Magecraft
            | Designation::MaxSpeed
            | Designation::Siege => None,
        }
    }

    pub(super) fn completed_dungeon(
        &mut self,
        players: Players,
        name: &str,
        negated: bool,
    ) -> String {
        let have = match (players == Players::You, negated) {
            (true, false) => "'ve",
            (false, false) => " has",
            (true, true) => " haven't",
            (false, true) => " hasn't",
        };
        format!("{}{have} completed {name}", self.player(players))
    }

    /// A room of a dungeon: its name, its effect, and the rooms it leads to, as its card
    /// prints them: "Forge — Put two +1/+1 counters on target creature. (Leads to: Trap!,
    /// Arena)". The trigger every room has is not printed (see CR 309.4c).
    pub(super) fn room(&mut self, room: &Room, ability: &Ability) -> String {
        let clauses = self.room_clauses(ability.body());
        let text = format!("{} — {}", room.name, sentences(&clauses));
        if room.is_bottommost() {
            return text;
        }
        format!("{text} (Leads to: {})", room.leads_to.join(", "))
    }

    /// A room prints closely related actions together, with its earlier cards named by pronoun.
    fn room_clauses(&mut self, body: Behavior) -> Vec<String> {
        let Behavior::Data(Effect::Sequence(effects)) = body else {
            return self.body(body);
        };
        match *effects {
            [
                exile @ Effect::Exile(Objects::LibraryTop { count, .. }),
                Effect::PermitCast {
                    player: Players::You,
                    cards: Objects::Those,
                    duration: Duration::Indefinite,
                    terms,
                },
            ] if *count > 1 && *terms == CastTerms::PLAIN.played() => {
                let mut clauses = self.effect(exile);
                clauses.push("you may play them".to_owned());
                return clauses;
            }
            [
                draw @ Effect::Draw {
                    player: Players::You,
                    count: Amount::Fixed(count),
                },
                Effect::Reveal(Objects::Those),
                Effect::MayCast {
                    player: Players::You,
                    card: Objects::Those,
                    free: true,
                    free_below: None,
                    copy: false,
                    face: CastFace::Up,
                    within_x: false,
                },
            ] if *count > 1 => {
                let mut clauses = self.effect(draw);
                clauses[0].push_str(" and reveal them");
                clauses.push("you may cast one of them without paying its mana cost".to_owned());
                return clauses;
            }
            [
                discard @ Effect::Discard {
                    player: Players::You,
                    ..
                },
                sacrifice @ Effect::SacrificeChosen {
                    player: Players::You,
                    distinct_types,
                    ..
                },
            ] if !distinct_types.is_empty() => {
                let mut clauses = self.effect(discard);
                let sacrifice = self.effect(sacrifice);
                clauses[0].push_str(" and ");
                clauses[0].push_str(&sacrifice[0]);
                return clauses;
            }
            _ => {}
        }
        self.body(body)
    }

    /// A leveler's level symbol and what it gives, a line each (see CR 711.2a): the symbol
    /// as LEVEL 2-6 or LEVEL 7+, then the base power and toughness, then each ability.
    pub(super) fn level_symbol_paragraph(&mut self, ability: &Ability) -> Option<String> {
        let layer = ability.layer()?;
        let (from, to) = layer.level_band()?;
        let mut lines = vec![match to {
            Some(to) => format!("LEVEL {from}-{to}"),
            None => format!("LEVEL {from}+"),
        }];
        for &modification in layer.modifications {
            let line =
                if let Modification::SetBasePt(Amount::Fixed(p), Amount::Fixed(t)) = modification {
                    format!("{p}/{t}")
                } else if let Modification::AddKeywords(set) = modification {
                    capitalized(&keywords(set).join(", "))
                } else if let Modification::Grant(ix) = modification {
                    // A level symbol's abilities are printed bare, each its own paragraph.
                    match self.face.and_then(|face| face.grants.get(ix.index())) {
                        Some(granted) => self.paragraph(granted),
                        None => "[granted ability]".to_owned(),
                    }
                } else {
                    "[unsupported level symbol part]".to_owned()
                };
            lines.push(line);
        }
        Some(lines.join("\n"))
    }
}

impl Ctx {
    /// A leveler's level symbol or a station card's station symbol and what it gives.
    pub(super) fn symbol_paragraph(&mut self, ability: &Ability) -> Option<String> {
        (self.level_symbol_paragraph(ability)).or_else(|| self.station_symbol_paragraph(ability))
    }

    /// A station symbol and what it gives, as Warmaker Gunship's "6+ | Flying" says: the symbol,
    /// then each keyword and granted ability, a line each (see CR 722.2a). The creature type and P/T it gives are
    /// printed beside the text box, not in it.
    pub(super) fn station_symbol_paragraph(&mut self, ability: &Ability) -> Option<String> {
        let layer = ability.layer()?;
        let n = layer.station_threshold()?;
        let mut lines = Vec::new();
        for &modification in layer.modifications {
            if let Modification::AddTypes(_) | Modification::SetBasePt(..) = modification {
                continue;
            }
            let line = if let Modification::AddKeywords(set) = modification {
                capitalized(&keywords(set).join(", "))
            } else if let Modification::Grant(ix) = modification {
                match self.face.and_then(|face| face.grants.get(ix.index())) {
                    Some(granted) => self.paragraph(granted),
                    None => "[granted ability]".to_owned(),
                }
            } else {
                "[unsupported station symbol part]".to_owned()
            };
            lines.push(line);
        }
        Some(format!("{n}+ | {}", lines.join("\n")))
    }
}

/// Chapter symbols use Roman numerals (see [CR 715.2a]).
///
/// [CR 715.2a]: https://yawgatog.com/resources/magic-rules/#R7152a
pub(super) fn roman(number: u8) -> String {
    let mut number = number;
    let mut text = String::new();
    for (value, symbol) in [
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while number >= value {
            text.push_str(symbol);
            number -= value;
        }
    }
    text
}

impl Ctx {
    /// [`Effect::ChangeSpeed`]: "your speed increases by 1", or "reduce that opponent's speed
    /// by 1".
    pub(super) fn speed_change(&mut self, player: Players, by: i8) -> String {
        let speed = self.possessive(player);
        if by < 0 {
            format!("reduce {speed} speed by {}", by.unsigned_abs())
        } else {
            format!("{speed} speed increases by {by}")
        }
    }
}
