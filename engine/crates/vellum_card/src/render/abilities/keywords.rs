//! The keyword lines of abilities: an ability that a keyword stands for is said as its keyword,
//! with Oracle's reminder text where `reminder` asks for it.

use super::encore::encore_line;
use super::{Ability, AbilityKind, Amount, Behavior, Ctx, Effect, Filter, Objects};
use super::{Measure, Replacement, Rewrite, TriggerEvent, mana_text};
use crate::render::filters::Kind;
use crate::render::words::counted;

impl Ctx {
    pub(super) fn keyword_line(&mut self, ability: &Ability, reminder: bool) -> Option<String> {
        if let Some(&Replacement {
            rewrite: Rewrite::Dredge(n),
            ..
        }) = ability.replacement()
        {
            return Some(format!("Dredge {n}"));
        }
        if let Some((quality, cost)) = ability.splice() {
            return Some(self.splice(quality, cost, reminder));
        }
        if let Some(line) = plot(ability, reminder) {
            return Some(line);
        }
        if let Some(line) = self.suspend(ability, reminder) {
            return Some(line);
        }
        // Cascade's whole ability (CR 702.85a).
        if let Behavior::Data(effect) = ability.body()
            && std::ptr::eq(effect, &raw const crate::ability::CASCADE)
            && ability
                .trigger()
                .is_some_and(|trigger| trigger.is_this(TriggerEvent::Casts))
        {
            return Some("Cascade".to_owned());
        }
        // Prowess's whole ability (CR 702.108a).
        if let Behavior::Data(effect) = ability.body()
            && std::ptr::eq(effect, &raw const crate::ability::PROWESS_BONUS)
            && ability
                .trigger()
                .is_some_and(|trigger| trigger.event == TriggerEvent::Casts)
        {
            return Some("Prowess".to_owned());
        }
        if let Some(line) = self.counter_keyword_line(ability, reminder) {
            return Some(line);
        }
        if let Some(line) = self.entry_keyword_line(ability, reminder) {
            return Some(line);
        }
        if let Some(line) = crate::render::block_keywords::block_keyword(ability, reminder)
            .or_else(|| crate::render::attack_keywords::attack_keyword(ability, reminder))
            .or_else(|| super::dies::dies_keyword(ability, reminder))
            .or_else(|| super::growth::growth_keyword(ability, reminder))
            .or_else(|| super::soulbond::soulbond_line(ability, reminder))
            .or_else(|| self.hideaway_line(ability, reminder))
            .or_else(|| self.ward(ability))
            .or_else(|| game_keyword(ability, reminder))
        {
            return Some(line);
        }
        // Storm's whole ability (CR 702.40a).
        if let Behavior::Data(Effect::CopySpell {
            spells: Objects::This,
            count: Amount::SpellsCastBefore,
            except: None,
            new_targets: true,
        }) = ability.body()
            && ability
                .trigger()
                .is_some_and(|trigger| trigger.is_this(TriggerEvent::Casts))
        {
            return Some("Storm".to_owned());
        }
        if let Some(line) = self.attach_to_new_token(ability, reminder) {
            return Some(line);
        }
        // Affinity's whole ability (CR 702.41a), with Oracle's reminder text.
        if ability.is_affinity()
            && let Some(rule) = ability.rule()
            && let Some(&quality) = Ability::affinity_quality(rule)
        {
            return Some(self.affinity(rule, quality, reminder));
        }
        if ability.is_cumulative_upkeep() {
            return Some(cumulative_upkeep(ability, reminder));
        }
        if ability.is_echo() {
            return Some(super::permanent_costs::echo_line(ability, reminder));
        }

        if let Some(n) = ability.annihilator_count() {
            return Some(annihilator(n, reminder));
        }
        if let Some(n) = ability.toxic_value() {
            return Some(toxic(n, reminder));
        }
        if let Some(line) = self.commander_line(ability, reminder) {
            return Some(line);
        }
        if ability.is_split_second() {
            return Some(split_second(reminder));
        }
        if ability.is_rebound() {
            return Some(rebound(reminder));
        }
        if ability.kind() != AbilityKind::Activated {
            return self.mobilize(ability, reminder);
        }
        if let Some(line) =
            encore_line(ability, reminder).or_else(|| self.graveyard_return_line(ability, reminder))
        {
            return Some(line);
        }
        self.activated_keyword_line(ability, reminder)
    }

    /// The keyword lines of activated abilities: level up, crew, equip, ninjutsu and cycling.
    fn activated_keyword_line(&mut self, ability: &Ability, reminder: bool) -> Option<String> {
        let cost = ability.cost();
        // Level up's whole ability (CR 702.87a).
        if ability.is_level_up() && cost.parts().is_empty() {
            return Some(format!("Level up {}", mana_text(cost.mana)));
        }
        // Saddle's and station's whole abilities (CR 702.171a, CR 702.184a), before crew,
        // whose cost saddle's is.
        if let Some(n) = ability.saddle_value() {
            return Some(format!("Saddle {n}"));
        }
        if ability.is_station() {
            return Some("Station".to_owned());
        }
        if let Some(Measure::TotalPower(n)) = cost.measure() {
            return Some(format!("Crew {n}"));
        }
        // Craft's whole ability (CR 702.167a).
        if ability.is_craft() {
            return self.craft_line(ability, reminder);
        }
        // Equip's whole ability (CR 702.6a): "[Cost]: Attach this permanent to target creature
        // you control. Activate only as a sorcery."
        if ability.is_equip() {
            return Some(format!("Equip {}", mana_text(cost.mana)));
        }
        // Reconfigure's first ability, whose line says the second too (CR 702.151a).
        if ability.is_reconfigure() {
            let mana = mana_text(cost.mana);
            return Some(if reminder {
                format!(
                    "Reconfigure {mana} ({mana}: Attach to target creature you control; or \
                     unattach from a creature. Reconfigure only as a sorcery. While attached, \
                     this isn't a creature.)"
                )
            } else {
                format!("Reconfigure {mana}")
            });
        }
        // Ninjutsu's whole ability (CR 702.49a), with Oracle's reminder text.
        if ability.is_ninjutsu() {
            let mana = mana_text(cost.mana);
            return Some(if reminder {
                format!(
                    "Ninjutsu {mana} ({mana}, Return an unblocked attacker you control to hand: \
                     Put this card onto the battlefield from your hand tapped and attacking.)"
                )
            } else {
                format!("Ninjutsu {mana}")
            });
        }
        self.cycling_line(ability, reminder)
    }

    /// "Affinity for artifacts (This spell costs {1} less to cast for each artifact you
    /// control.)" ([CR 702.41a]).
    ///
    /// [CR 702.41a]: https://yawgatog.com/resources/magic-rules/#R70241a
    fn affinity(&mut self, rule: &crate::RuleChange, quality: Filter, reminder: bool) -> String {
        let quality = self.noun(quality, Kind::Permanent).plural(Kind::Permanent);
        if !reminder {
            return format!("Affinity for {quality}");
        }
        let crate::Governed::SpellCosts {
            change: crate::SpellCost::LessBy(&Amount::Count(&objects)),
            ..
        } = rule.what
        else {
            unreachable!("affinity counts permanents");
        };
        let each = self.one_of_counted(objects);
        format!("Affinity for {quality} (This spell costs {{1}} less to cast for each {each}.)")
    }
}

impl Ctx {
    /// Splice's keyword line ([CR 702.47a]), "Splice onto Arcane {1}{R}", with Oracle's
    /// reminder text. The quality is said as the spell's adjectives, as Oracle says "Arcane".
    ///
    /// [CR 702.47a]: https://yawgatog.com/resources/magic-rules/#R70247a
    fn splice(&mut self, quality: &Filter, cost: crate::ManaCost, reminder: bool) -> String {
        // The keyword names the quality alone ("Splice onto Arcane"), and its reminder the
        // spell that has it ("an Arcane spell").
        let spell = self.noun(*quality, Kind::Spell).singular(Kind::Spell);
        let named = spell.strip_suffix(" spell").unwrap_or(&spell);
        let cost = mana_text(cost);
        if !reminder {
            return format!("Splice onto {named} {cost}");
        }
        let article = crate::render::words::article(&spell);
        format!(
            "Splice onto {named} {cost} (As you cast {article} {spell}, you may reveal this card \
             from your hand and pay its splice cost. If you do, add this card's effects to that \
             spell.)"
        )
    }

    /// Suspend's keyword line (CR 702.62a), which says its three abilities, with Oracle's
    /// reminder text. A creature card's reminder adds the haste its cast gets.
    fn suspend(&self, ability: &Ability, reminder: bool) -> Option<String> {
        let n = ability.suspend_time()?;
        let cost = mana_text(ability.cost().mana);
        let line = format!("Suspend {n}\u{2014}{cost}");
        if !reminder {
            return Some(line);
        }
        let counters = counted(n, "time counter", "time counters");
        let creature = self
            .face
            .is_some_and(|face| face.types.contains(crate::Types::CREATURE));
        let haste = if creature { " It has haste." } else { "" };
        Some(format!(
            "{line} (Rather than cast this card from your hand, you may pay {cost} and exile it \
             with {counters} on it. At the beginning of your upkeep, remove a time counter. When \
             the last is removed, you may cast it without paying its mana cost.{haste})"
        ))
    }
}

/// Plot's whole ability (CR 702.170a), with Oracle's reminder text.
fn plot(ability: &Ability, reminder: bool) -> Option<String> {
    if !ability.is_plot() {
        return None;
    }
    let cost = mana_text(ability.cost().mana);
    Some(if reminder {
        format!(
            "Plot {cost} (You may pay {cost} and exile this card from your hand. Cast it as a \
             sorcery on a later turn without paying its mana cost. Plot only as a sorcery.)"
        )
    } else {
        format!("Plot {cost}")
    })
}

impl Ctx {
    /// Living weapon's and job select's whole ability: "When this Equipment enters, create
    /// [a token], then attach this Equipment to it." Living weapon's token is a Phyrexian Germ
    /// (CR 702.92a), and job select's a Hero (CR 702.182a). With another token the ability is
    /// said in full.
    fn attach_to_new_token(&mut self, ability: &Ability, reminder: bool) -> Option<String> {
        let Behavior::Data(Effect::Sequence(
            [
                Effect::CreateTokens {
                    token,
                    count: Amount::Fixed(1),
                    ..
                },
                Effect::Attach {
                    objects: Objects::This,
                    to: Objects::Those,
                },
            ],
        )) = ability.body()
        else {
            return None;
        };
        if !ability
            .trigger()
            .is_some_and(|trigger| trigger.is_this(TriggerEvent::Enters))
        {
            return None;
        }
        let face = token.faces.first()?;
        let subtypes = face.subtypes.read(&self.words);
        let named = |name: &str| subtypes.iter().any(|s| s.name() == name);
        let keyword = if named("Germ") {
            "Living weapon"
        } else if named("Hero") {
            "Job select"
        } else {
            return None;
        };
        if !reminder {
            return Some(keyword.to_owned());
        }
        let made = self.tokens(token, Amount::Fixed(1));
        Some(format!(
            "{keyword} (When this Equipment enters, create {made}, then attach this to it.)"
        ))
    }
}

/// Cumulative upkeep's whole ability (CR 702.24a): a mana cost follows the keyword after a
/// space, and a cost of life after a dash, as a sentence. The definition check takes mana
/// alone or life alone.
fn cumulative_upkeep(ability: &Ability, reminder: bool) -> String {
    let cost = ability.cost();
    let keyword = match cost.parts() {
        [crate::CostPart::Life(n)] => format!("Cumulative upkeep\u{2014}Pay {n} life."),
        _ => format!("Cumulative upkeep {}", mana_text(cost.mana)),
    };
    if !reminder {
        return keyword;
    }
    format!(
        "{keyword} (At the beginning of your upkeep, put an age counter on this permanent, then \
         sacrifice it unless you pay its upkeep cost for each age counter on it.)"
    )
}

impl Ctx {
    /// Ward's whole ability (CR 702.21a): a cost of mana alone follows the keyword after a
    /// space, "Ward {4}", and any other cost after a dash, as a sentence, "Ward—Pay 2 life.".
    /// Oracle prints no reminder text for it.
    fn ward(&mut self, ability: &Ability) -> Option<String> {
        let cost = ability.ward_cost()?;
        Some(if cost.parts().is_empty() {
            format!("Ward {}", mana_text(cost.mana))
        } else {
            format!("Ward\u{2014}{}.", self.cost_text(&cost))
        })
    }
}

/// Annihilator's whole ability (CR 702.86a), "Annihilator 2", with Oracle's reminder text.
fn annihilator(n: u8, reminder: bool) -> String {
    if reminder {
        let permanents = crate::render::words::counted(n, "permanent", "permanents");
        format!(
            "Annihilator {n} (Whenever this creature attacks, defending player sacrifices \
             {permanents} of their choice.)"
        )
    } else {
        format!("Annihilator {n}")
    }
}

/// Split second's whole ability (CR 702.61a), with Oracle's reminder text.
fn split_second(reminder: bool) -> String {
    if reminder {
        "Split second (As long as this spell is on the stack, players can't cast spells or \
         activate abilities that aren't mana abilities.)"
            .to_owned()
    } else {
        "Split second".to_owned()
    }
}

/// Rebound's whole ability (CR 702.88a), with Oracle's reminder text.
fn rebound(reminder: bool) -> String {
    if reminder {
        "Rebound (If you cast this spell from your hand, exile it as it resolves. At the \
         beginning of your next upkeep, you may cast this card from exile without paying its \
         mana cost.)"
            .to_owned()
    } else {
        "Rebound".to_owned()
    }
}

/// A keyword that gives the game or a player a state of its own: daybound and nightbound (day
/// and night), and start your engines! (a player's speed).
fn game_keyword(ability: &Ability, reminder: bool) -> Option<String> {
    day_night(ability, reminder).or_else(|| start_your_engines(ability, reminder))
}

/// Daybound's or nightbound's whole ability (CR 702.145b, CR 702.145e), with Oracle's
/// reminder text.
fn day_night(ability: &Ability, reminder: bool) -> Option<String> {
    let daybound = ability.is_daybound();
    if !daybound && !ability.is_nightbound() {
        return None;
    }
    Some(match (daybound, reminder) {
        (true, true) => "Daybound (If a player casts no spells during their own turn, it \
                         becomes night next turn.)"
            .to_owned(),
        (false, true) => "Nightbound (If a player casts at least two spells during their own \
                          turn, it becomes day next turn.)"
            .to_owned(),
        (true, false) => "Daybound".to_owned(),
        (false, false) => "Nightbound".to_owned(),
    })
}

/// Toxic's whole ability (CR 702.164a), "Toxic 1", with Oracle's reminder text.
fn toxic(n: u8, reminder: bool) -> String {
    if reminder {
        let counters = crate::render::words::counted(n, "poison counter", "poison counters");
        format!("Toxic {n} (Players dealt combat damage by this creature also get {counters}.)")
    } else {
        format!("Toxic {n}")
    }
}

/// Start your engines! (CR 702.179a), with Oracle's reminder text.
fn start_your_engines(ability: &Ability, reminder: bool) -> Option<String> {
    if !ability.is_start_your_engines() {
        return None;
    }
    Some(if reminder {
        "Start your engines! (If you have no speed, it starts at 1. It increases once on each of \
         your turns when an opponent loses life. Max speed is 4.)"
            .to_owned()
    } else {
        "Start your engines!".to_owned()
    })
}
