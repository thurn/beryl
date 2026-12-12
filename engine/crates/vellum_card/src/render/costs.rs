//! The template of a cost ([`Cost`]) as it is written before an activated ability's colon
//! or after "as an additional cost to cast this spell".

use super::Ctx;
use super::filters::{Kind, zone_name};
use super::words::{
    capitalized, counted, list, mana_text, mana_text_in_pair_order, number, with_article,
};
use crate::ability::{Ability, Limit, Timing};
use crate::cost::{Chosen, Cost, CostAction, CostPart, Measure};
use crate::effect::{Amount, Comparison, Condition, Players};
use crate::ids::Zone;
use crate::{AbilityCost, AbilityKind, AbilitySources, CounterKind, Objects, Words};

/// Counter symbols for a payment, or the amount and kind for an unnamed symbol.
pub fn counter_payment(kind: CounterKind, count: u8) -> String {
    if kind == CounterKind::Energy {
        "{E}".repeat(usize::from(count))
    } else {
        let name = kind.name();
        counted(
            count,
            &format!("{name} counter"),
            &format!("{name} counters"),
        )
    }
}

impl Ctx {
    /// Timing, limits and cost changes printed after an activated ability's effect.
    pub(super) fn activation_instructions(&mut self, ability: &Ability, text: &mut String) {
        use std::fmt::Write as _;
        match ability.timing() {
            Timing::Sorcery => text.push_str(" Activate only as a sorcery."),
            Timing::YourTurn => text.push_str(" Activate only during your turn."),
            // Suspend's special action says its timing in the keyword's own words.
            Timing::Instant | Timing::AsInstant | Timing::AsCastable => {}
        }
        match (ability.condition(), ability.limit()) {
            (Some(&condition), Limit::OnceEachTurn) => {
                let condition = self.condition(condition);
                let _ = write!(
                    text,
                    " Activate only if {condition} and only once each turn."
                );
            }
            (Some(&condition), _) => {
                let condition = self.condition(condition);
                let _ = write!(text, " Activate only if {condition}.");
            }
            (None, Limit::OnceEachTurn) => text.push_str(" Activate only once each turn."),
            (None, _) => {}
        }
        if let Some(amount) = ability.cost_reduction() {
            let reduction = self.less_by(*amount, "activate");
            let _ = write!(text, " This ability costs {reduction}.");
        }
        self.limit_reminder(ability, text);
    }

    /// A change to what other sources' activated abilities cost: "Enchanted artifact's
    /// activated abilities cost {2} less to activate. This effect can't reduce the mana in that
    /// cost to less than one mana." `who` names the players who activate them.
    pub(super) fn ability_cost_change(&mut self, cost: AbilityCost, who: &str) -> String {
        use std::fmt::Write as _;
        let mut abilities = self.activated_abilities_of(cost.sources, who);
        if !cost.mana_abilities {
            abilities.push_str(" that aren't mana abilities");
        }
        let less = mana_text(crate::ManaCost::generic(cost.less));
        let mut text = format!("{abilities} cost {less} less to activate");
        if cost.min_mana > 0 {
            let mana = number(cost.min_mana);
            let _ = write!(
                text,
                ". This effect can't reduce the mana in that cost to less than {mana} mana"
            );
        }
        text
    }

    /// The activated abilities of the sources a rule change names: "enchanted artifact's
    /// activated abilities", "activated abilities of creatures you control", "abilities you
    /// activate". `who` names the players who activate them.
    pub(super) fn activated_abilities_of(&mut self, sources: AbilitySources, who: &str) -> String {
        match sources {
            AbilitySources::AttachedTo => {
                let permanent = self.objects(Objects::AttachedTo);
                format!("{permanent}'s activated abilities")
            }
            AbilitySources::Matching(filter) => {
                let permanents = self.noun(filter, Kind::Permanent).plural(Kind::Permanent);
                format!("activated abilities of {permanents}")
            }
            AbilitySources::Any => format!("abilities {who} activate"),
            AbilitySources::Named(_) => {
                "activated abilities of sources with the chosen name".to_owned()
            }
        }
    }

    /// The reminder text of boast, exhaust or power-up, which a face prints after the first
    /// ability with that keyword only.
    pub(super) fn limit_reminder(&self, ability: &Ability, text: &mut String) {
        let reminder = match ability.limit() {
            Limit::Boast => {
                "(Activate only if this creature attacked this turn and only once each turn.)"
            }
            Limit::Exhaust => "(Activate each exhaust ability only once.)",
            Limit::PowerUp => {
                "(Activate each power-up ability only once. Reduce the cost by its mana cost if \
                 it entered this turn.)"
            }
            Limit::None | Limit::OnceEachTurn => return,
        };
        // An ability rendered on its own, not from its place on a face, has its reminder.
        let first = self.face.is_none_or(|face| {
            face.abilities
                .iter()
                .position(|other| std::ptr::eq(other, ability))
                .is_none_or(|at| {
                    face.abilities[..at]
                        .iter()
                        .all(|other| other.limit() != ability.limit())
                })
        });
        if first {
            text.push(' ');
            text.push_str(reminder);
        }
    }

    /// The sentence offering a spell's alternative cost, with its condition when printed.
    pub(super) fn alternative_casting(
        &mut self,
        cost: Cost,
        condition: Option<&Condition>,
    ) -> String {
        let mut actions = self.cost_actions(cost);
        if !cost.mana.is_zero() {
            actions.insert(0, format!("pay {}", mana_text(cost.mana)));
        }
        let payment = if actions.is_empty() {
            "cast it without paying its mana cost".to_owned()
        } else {
            format!(
                "{} rather than pay this spell's mana cost",
                list(&actions, "and")
            )
        };
        match condition {
            Some(Condition::Compare(
                Amount::SpellsCastThisGame(Players::You),
                Comparison::Equal,
                Amount::Fixed(0),
            )) => format!(
                "If this spell is the first spell you've cast this game, you may {payment}."
            ),
            Some(Condition::Not(Condition::TurnOf(Players::You))) => {
                format!("If it's not your turn, you may {payment}.")
            }
            Some(condition) => format!("If {}, you may {payment}.", self.condition(*condition)),
            None => format!("You may {payment}."),
        }
    }

    /// A cost as it is written before the colon
    /// ([CR 602.1a](https://yawgatog.com/resources/magic-rules/#R6021a)): "{2}, {T}",
    /// "{T}, Sacrifice this land", "+2", "Waterbend {3}".
    pub(super) fn cost_text(&mut self, cost: &Cost) -> String {
        if let Some(loyalty) = cost.loyalty_change() {
            // A minus sign, as printed, rather than a hyphen.
            return match loyalty {
                0 => "0".to_owned(),
                l if l > 0 => format!("+{l}"),
                l => format!("\u{2212}{}", l.unsigned_abs()),
            };
        }
        let mut parts = Vec::new();
        if matches!(cost.measure(), Some(Measure::ForGeneric(_))) {
            parts.push(format!("Waterbend {}", mana_text(cost.mana)));
        } else if !cost.mana.is_zero() {
            // A two-color cost reads in its pair's order, "{3}{G}{W}", as a mana cost does.
            parts.push(mana_text_in_pair_order(cost.mana));
        }
        parts.extend(self.cost_actions(*cost).iter().map(|a| capitalized(a)));
        if parts.is_empty() {
            "{0}".to_owned()
        } else {
            parts.join(", ")
        }
    }

    /// What paying a cost does besides its mana, each part as an instruction: "{T}",
    /// "sacrifice this land", "exile six cards from your graveyard", "pay 3 life".
    pub(super) fn cost_actions(&mut self, cost: Cost) -> Vec<String> {
        cost.parts()
            .iter()
            .filter_map(|&part| self.cost_part(part))
            .collect()
    }

    /// One part of a cost as an instruction, or `None` for one the cost says elsewhere: a
    /// loyalty change, or the tapping of a waterbend cost.
    pub(super) fn cost_part(&mut self, part: CostPart) -> Option<String> {
        Some(match part {
            CostPart::This(CostAction::Tap) => "{T}".to_owned(),
            CostPart::This(CostAction::Sacrifice) => format!("sacrifice {}", self.this),
            CostPart::This(CostAction::ReturnToHand) => {
                format!("return {} to its owner's hand", self.this)
            }
            CostPart::This(CostAction::Discard) => "discard this card".to_owned(),
            // An ability that works only in a hand calls its card "this card": "Exile this card
            // from your hand: Add {R}."
            CostPart::This(CostAction::Exile)
                if self
                    .ability
                    .is_some_and(|a| a.zones() == crate::ZoneSet::HAND) =>
            {
                "exile this card from your hand".to_owned()
            }
            // And one that works only in a graveyard: "Exile this card from your graveyard:
            // Draw two cards."
            CostPart::This(CostAction::Exile)
                if self
                    .ability
                    .is_some_and(|a| a.zones() == crate::ZoneSet::GRAVEYARD) =>
            {
                "exile this card from your graveyard".to_owned()
            }
            CostPart::This(CostAction::Exile) => format!("exile {}", self.this),
            CostPart::This(CostAction::Reveal) => "reveal this card".to_owned(),
            CostPart::This(CostAction::RemoveCounter(kind)) => {
                format!(
                    "remove {} counter from {}",
                    with_article(kind.name()),
                    self.this
                )
            }
            CostPart::This(CostAction::RemoveCounters(kind, n)) => format!(
                "remove {} {} counters from {}",
                super::words::number(n),
                kind.name(),
                self.this
            ),
            CostPart::This(CostAction::PutCounters(kind, n)) => format!(
                "put {} on {}",
                if n == 1 {
                    format!("{} counter", with_article(kind.name()))
                } else {
                    format!("{} {} counters", number(n), kind.name())
                },
                self.this
            ),
            CostPart::Chosen(action, chosen) => return self.chosen(action, chosen),
            CostPart::Materials(chosen) => return self.materials(chosen),
            CostPart::Loyalty(_) => return None,
            CostPart::Life(n) => format!("pay {n} life"),
            CostPart::PayCounters(kind, n) => counter_payment(kind, n),
            CostPart::DiscardHand => "discard your hand".to_owned(),
            // "blight 2 or pay {1}": an alternative of mana alone is paid, and each other is
            // its instructions.
            CostPart::OneOf(costs) => {
                let each: Vec<String> = costs
                    .iter()
                    .map(|c| {
                        if c.parts().is_empty() {
                            format!("pay {}", mana_text_in_pair_order(c.mana))
                        } else if c.mana.is_zero() {
                            list(&self.cost_actions(*c), "and")
                        } else {
                            self.cost_text(c)
                        }
                    })
                    .collect();
                list(&each, "or")
            }
        })
    }

    /// A cost part that acts on objects its payer chooses: "sacrifice another creature",
    /// "exile a blue card from your hand", "tap any number of untapped creatures you
    /// control with total power 5 or more".
    fn chosen(&mut self, action: CostAction, chosen: Chosen) -> Option<String> {
        if let CostAction::PutCounters(kind, n) = action {
            return self.put_counters(kind, n, chosen);
        }
        let verb = match action {
            CostAction::Tap => "tap",
            CostAction::Sacrifice => "sacrifice",
            CostAction::ReturnToHand => "return",
            CostAction::Discard => "discard",
            CostAction::Exile => "exile",
            CostAction::Reveal => "reveal",
            CostAction::RemoveCounter(_) => "remove a counter from",
            CostAction::RemoveCounters(..) => "remove counters from",
            CostAction::PutCounters(..) => unreachable!("said by `put_counters`"),
        };
        let kind = match chosen.zone {
            Zone::Battlefield | Zone::Nowhere | Zone::Stack => Kind::Permanent,
            Zone::Library
            | Zone::Hand
            | Zone::Graveyard
            | Zone::Exile
            | Zone::Merged
            | Zone::Command => Kind::Card(None),
        };
        let from = match chosen.zone {
            Zone::Library | Zone::Graveyard | Zone::Exile => {
                format!(" from your {}", zone_name(chosen.zone))
            }
            Zone::Hand if action != CostAction::Discard => " from your hand".to_owned(),
            Zone::Hand
            | Zone::Battlefield
            | Zone::Stack
            | Zone::Nowhere
            | Zone::Merged
            | Zone::Command => String::new(),
        };
        let things = self.chosen_things(chosen, kind)?;
        if action == CostAction::ReturnToHand {
            let hand = if chosen.measure == Measure::Count(1) {
                "its owner's hand"
            } else {
                "their owners' hands"
            };
            return Some(format!("{verb} {things} you control to {hand}"));
        }
        // "with four or more card types among them" follows where the cards come from.
        let among = match chosen.measure {
            Measure::CardTypes(n) => format!(" with {} or more card types among them", number(n)),
            Measure::Count(_)
            | Measure::TotalPower(_)
            | Measure::ForGeneric(_)
            | Measure::ForMana
            | Measure::AtLeast(_) => String::new(),
        };
        Some(format!("{verb} {things}{from}{among}"))
    }

    /// "blight 2" (see CR 701.68a), or "put a +1/+1 counter on a creature you control".
    fn put_counters(&mut self, kind: CounterKind, n: u8, chosen: Chosen) -> Option<String> {
        if chosen == blight_chosen() && kind == CounterKind::MinusOne {
            return Some(format!("blight {n}"));
        }
        let things = self.chosen_things(chosen, Kind::Permanent)?;
        let counters = if n == 1 {
            format!("{} counter", with_article(kind.name()))
        } else {
            format!("{} {} counters", number(n), kind.name())
        };
        Some(format!("put {counters} on {things} you control"))
    }

    fn chosen_things(&mut self, chosen: Chosen, kind: Kind) -> Option<String> {
        let noun = self.noun(chosen.filter, kind);
        Some(match chosen.measure {
            Measure::Count(1) if chosen.other => format!("another {}", noun.singular(kind)),
            Measure::Count(1) => noun.indefinite(kind),
            Measure::Count(n) if chosen.other => {
                format!("{} other {}", number(n), noun.plural(kind))
            }
            Measure::Count(n) => counted(n, &noun.singular(kind), &noun.plural(kind)),
            Measure::TotalPower(n) => format!(
                "any number of {}untapped {} with total power {n} or more",
                if chosen.other { "other " } else { "" },
                noun.plural(kind)
            ),
            Measure::CardTypes(_) => format!(
                "any number of {}{}",
                if chosen.other { "other " } else { "" },
                noun.plural(kind)
            ),
            Measure::AtLeast(n) => format!("{} or more {}", number(n), noun.plural(kind)),
            Measure::ForGeneric(_) | Measure::ForMana => return None,
        })
    }

    /// Craft's materials as its reminder text says them: "exile a creature you
    /// control or a creature card from your graveyard", "exile three creatures you control
    /// and/or creature cards from your graveyard".
    fn materials(&mut self, chosen: Chosen) -> Option<String> {
        // The materials are never the object the cost is on, which the cost exiles itself.
        let chosen = Chosen {
            other: false,
            ..chosen
        };
        let permanents = self.chosen_things(chosen, Kind::Permanent)?;
        let card = Kind::Card(None);
        let noun = self.noun(chosen.filter, card);
        Some(if chosen.measure == Measure::Count(1) {
            let card = noun.indefinite(card);
            format!("exile {permanents} you control or {card} from your graveyard")
        } else {
            let cards = noun.plural(card);
            format!("exile {permanents} you control and/or {cards} from your graveyard")
        })
    }
}

/// The objects blight chooses: one creature its payer controls (CR 701.68a).
fn blight_chosen() -> Chosen {
    match CostPart::blight(1) {
        CostPart::Chosen(_, chosen) => chosen,
        CostPart::This(_)
        | CostPart::Loyalty(_)
        | CostPart::Life(_)
        | CostPart::OneOf(_)
        | CostPart::DiscardHand
        | CostPart::PayCounters(..)
        | CostPart::Materials(_) => unreachable!("blight chooses a creature"),
    }
}

/// Blight's reminder text, for a cost with a blight part among its parts or their alternatives:
/// "(To blight 2, put two -1/-1 counters on a creature you control.)".
pub(super) fn blight_reminder(parts: &[CostPart]) -> Option<String> {
    parts.iter().find_map(|part| match part {
        CostPart::Chosen(CostAction::PutCounters(CounterKind::MinusOne, n), chosen)
            if *chosen == blight_chosen() =>
        {
            let counters = if *n == 1 {
                "a -1/-1 counter".to_owned()
            } else {
                format!("{} -1/-1 counters", number(*n))
            };
            Some(format!(
                "(To blight {n}, put {counters} on a creature you control.)"
            ))
        }
        CostPart::OneOf(costs) => costs.iter().find_map(|c| blight_reminder(c.parts())),
        CostPart::This(_)
        | CostPart::Chosen(..)
        | CostPart::Loyalty(_)
        | CostPart::Life(_)
        | CostPart::DiscardHand
        | CostPart::PayCounters(..)
        | CostPart::Materials(_) => None,
    })
}

/// A cost as Oracle text writes it: "{2}, {T}", "Sacrifice three creatures", "Pay 3 life".
pub fn render_cost(cost: &Cost) -> String {
    Ctx::bare(AbilityKind::Spell).cost_text(cost)
}

/// What a battlefield cost chooses, with its article or count, read through text changes.
pub fn render_cost_permanents(chosen: Chosen, words: &Words) -> Option<String> {
    let mut ctx = Ctx {
        words: *words,
        ..Ctx::bare(AbilityKind::Spell)
    };
    ctx.chosen_things(chosen, Kind::Permanent)
}
