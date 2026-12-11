//! The number shape: one of the numbers offered, set and then confirmed.
//!
//! Its first purpose is the value of X
//! ([CR 601.2b](https://yawgatog.com/resources/magic-rules/#R6012b): "If the spell has a
//! variable cost that will be paid as it's being cast (such as an {X} in its mana cost; see
//! rule 107.3), the player announces the value of that variable"). The prompt opens at the
//! least value, says the value on its button beside Cancel, and works out what each makes the spell cost
//! ([CR 601.2f](https://yawgatog.com/resources/magic-rules/#R6012f): "The total cost is the
//! mana cost or alternative cost (as determined in rule 601.2b), plus all additional costs and
//! cost increases, and minus all cost reductions"), with what the engine's default payment of
//! it would tap marked. Its answer continues the cast it is announced for.
//!
//! Its second is how many of a cost's Phyrexian symbols are paid with 2 life
//! ([CR 107.4f](https://yawgatog.com/resources/magic-rules/#R1074f): "A Phyrexian mana symbol
//! represents a cost that can be paid either with one mana of its color or by paying 2 life").
//! As Arena's "Select Cost" draws it (`g_Oit-lEcs4 10:46`), the prompt shows the cost symbol
//! by symbol, and a click on a Phyrexian symbol switches it between mana and life; the value
//! is how many are paid with life, and a symbol switches only to a value the decision offers.

use vellum_engine::card::{Prompt, Purpose};
use vellum_messages::{Arg, Msg};

use super::held::labelled;
use super::held::{Clicked, Run, Step};
use super::{
    ButtonId, ButtonKind, Click, CostSymbol, Marked, Phyrexian, PromptButton, PromptView, ShapeBody,
};
use crate::protocol::{Candidate, DecisionView};
use crate::protocol::{ObjectId, mana_text};
use crate::script::{Mark, Subject};

/// The state of a prompt of the number shape.
#[derive(Clone, Debug)]
pub(crate) struct Number {
    purpose: Purpose,
    /// Current value and inclusive maximum for a contiguous range.
    range: Option<(u64, u64)>,
    /// The numbers offered, ascending.
    values: Vec<Value>,
    /// The one set, by its place among `values`.
    at: usize,
    confirm: Msg,
    /// The button that takes back the cast the number is announced for, where it may be.
    cancel: Option<Msg>,
    /// For the Phyrexian symbols of a cost: the cost symbol by symbol, each with whether it
    /// is paid with life (always false for a symbol that is not Phyrexian). Empty otherwise.
    symbols: Vec<(String, bool)>,
}

/// A number the decision offers.
#[derive(Clone, Debug)]
struct Value {
    n: u64,
    /// Its candidate.
    index: u16,
    /// What it means, where it means more than itself: the total cost an X makes.
    detail: Option<String>,
    /// The permanents the engine's default payment at this value would tap.
    taps: Vec<ObjectId>,
}

impl Number {
    /// The state the number prompt of `record`, for `purpose` of `decision`, opens in.
    pub(crate) fn open(
        purpose: Purpose,
        decision: &DecisionView,
        record: &Prompt,
    ) -> Option<Number> {
        let mut values: Vec<Value> = (decision.candidates.iter().enumerate())
            .filter_map(|(i, candidate)| {
                let Candidate::Number { n } = candidate.option else {
                    return None;
                };
                let payment = candidate.payments.first();
                Some(Value {
                    n,
                    index: u16::try_from(i).ok()?,
                    detail: payment.and_then(|payment| payment.cost.clone()),
                    taps: payment.map(|p| p.taps.clone()).unwrap_or_default(),
                })
            })
            .collect();
        values.sort_by_key(|value| value.n);
        let phyrexian = purpose == Purpose::PhyrexianCost;
        let range = match decision.prompt.body {
            ShapeBody::Number {
                range_max: Some(max),
                ..
            } => Some((0, max)),
            _ => None,
        };
        let mut number = (range.is_some() || !values.is_empty()).then(|| Number {
            purpose,
            range,
            values,
            at: 0,
            confirm: decision.prompt.words.confirm.clone(),
            cancel: ((phyrexian
                || matches!(
                    purpose,
                    Purpose::X | Purpose::Replicate | Purpose::Multikicker
                ))
                && decision.cancellable)
                .then(|| decision.prompt.words.cancel.clone()),
            symbols: if phyrexian {
                cost_symbols(&mana_text(record.cost))
            } else {
                Vec::new()
            },
        })?;
        if let Some(value) = number.values.first() {
            number.pay_first_with_life(value.n);
        }
        Some(number)
    }

    /// Pays the first `n` Phyrexian symbols with life and the rest with mana.
    fn pay_first_with_life(&mut self, n: u64) {
        let mut left = n;
        for (symbol, life) in &mut self.symbols {
            *life = is_phyrexian(symbol) && left > 0;
            left -= u64::from(*life);
        }
    }

    /// The place among `values` of the value that switching the symbol at `index` of the
    /// cost leaves, if that symbol is Phyrexian and the decision offers the value.
    fn switched(&self, index: usize) -> Option<usize> {
        let (symbol, life) = self.symbols.get(index)?;
        if !is_phyrexian(symbol) {
            return None;
        }
        let n = self.values[self.at].n;
        let to = if *life {
            n.checked_sub(1)?
        } else {
            n.checked_add(1)?
        };
        self.values.iter().position(|value| value.n == to)
    }

    pub(crate) fn click(&mut self, click: Click) -> Clicked {
        if let Some((value, max)) = &mut self.range {
            return match click {
                Click::Number { n, on: None } if n <= *max && n != *value => {
                    *value = n;
                    Clicked::Changed
                }
                Click::Button {
                    button: ButtonId::Confirm,
                } => Clicked::Answers(Run::new(self.purpose, [Step::Number(*value)]).continuing()),
                _ => Clicked::Same,
            };
        }
        match click {
            Click::Number { n, on: None } => {
                match self.values.iter().position(|value| value.n == n) {
                    Some(at) if at != self.at => {
                        self.at = at;
                        self.pay_first_with_life(n);
                        Clicked::Changed
                    }
                    _ => Clicked::Same,
                }
            }
            Click::Entry { index } => match self.switched(usize::from(index)) {
                Some(at) => {
                    self.at = at;
                    let life = &mut self.symbols[usize::from(index)].1;
                    *life = !*life;
                    Clicked::Changed
                }
                None => Clicked::Same,
            },
            Click::Button {
                button: ButtonId::Confirm,
            } => {
                let index = self.values[self.at].index;
                Clicked::Answers(Run::new(self.purpose, [Step::Index(index)]).continuing())
            }
            _ => Clicked::Same,
        }
    }

    pub(crate) fn show(&self, view: &mut PromptView) {
        let range_value;
        let value = if let Some((n, _)) = self.range {
            range_value = Value {
                n,
                index: 0,
                detail: None,
                taps: Vec::new(),
            };
            &range_value
        } else {
            &self.values[self.at]
        };
        let marked = if self.purpose == Purpose::CombatDamage {
            &view.about
        } else {
            &value.taps
        };
        view.marks = (marked.iter())
            .map(|&slot| Marked {
                on: Subject::Object { slot },
                mark: Mark::Suggested,
            })
            .collect();
        let count = i64::try_from(value.n).unwrap_or(i64::MAX);
        // Replicate and counter payments say the amount on the button. Phyrexian
        // payment shows it through its symbols. Other number prompts have a caption, which
        // the button for X draws under its label inside it ("Pay" over "X = 2",
        // `0VsYGs88NXA 55:32.5`).
        view.buttons = vec![PromptButton {
            id: ButtonId::Confirm,
            label: match self.purpose {
                Purpose::Replicate if value.n != 0 => Msg::prompt_replicate_confirm(count),
                Purpose::Multikicker if value.n != 0 => Msg::prompt_multikicker_confirm(count),
                Purpose::PayAnyCounters => Msg::prompt_pay_any_counters_confirm(
                    i64::try_from(value.n)
                        .map_or_else(|_| Arg::from(value.n.to_string()), Arg::from),
                ),
                _ => self.confirm.clone(),
            },
            caption: match self.purpose {
                Purpose::CombatDamage => Msg::literal(value.n.to_string()),
                Purpose::PhyrexianCost
                | Purpose::Replicate
                | Purpose::Multikicker
                | Purpose::PayAnyCounters => Msg::default(),
                _ => Msg::prompt_x_value(count),
            },
            enabled: true,
            primary: true,
            kind: ButtonKind::Other,
        }];
        if let Some(cancel) = &self.cancel {
            view.buttons
                .push(labelled(ButtonId::Cancel, cancel.clone(), true, false));
        }
        view.body = ShapeBody::Number {
            values: if self.range.is_some() {
                Vec::new()
            } else {
                self.values.iter().map(|value| value.n).collect()
            },
            range_max: self.range.map(|(_, max)| max),
            value: value.n,
            detail: value.detail.clone().map(Msg::Literal),
            symbols: (self.symbols.iter().enumerate())
                .map(|(i, (symbol, life))| CostSymbol {
                    symbol: symbol.clone(),
                    phyrexian: is_phyrexian(symbol).then(|| Phyrexian {
                        life: *life,
                        enabled: self.switched(i).is_some(),
                    }),
                })
                .collect(),
        };
    }
}

/// The symbols of `cost`, written as Oracle text writes costs ("{1}{B/P}{B/P}"), each paid
/// with mana for now.
fn cost_symbols(cost: &str) -> Vec<(String, bool)> {
    (cost.split_inclusive('}'))
        .filter(|symbol| symbol.starts_with('{'))
        .map(|symbol| (symbol.to_owned(), false))
        .collect()
}

/// Whether `symbol`, such as "{B/P}", is a Phyrexian symbol.
fn is_phyrexian(symbol: &str) -> bool {
    symbol.ends_with("/P}")
}
