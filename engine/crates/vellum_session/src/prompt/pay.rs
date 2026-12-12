//! The pay shape: a cost paid by tapping permanents the player picks.
//!
//! One prompt serves every cost paid this way: mana, from a payment plan or one source at a
//! time; permanents tapped in place of mana; permanents whose power is counted. The player
//! picks the permanents that pay; the session says what else could, what its default would
//! tap for the rest (`suggested`), what is left to pay, and whether the default can pay it,
//! which the Auto button then does (UI Conventions, "Paying with permanents").
//!
//! The engine takes most such costs one permanent at a time (`taps.rs`), and a cost in mana
//! alone as one of the payment plans it offers ([`Plans`]). Where the purpose has a confirm
//! button, the button answers once the picks pay the cost in full; where it has none, the
//! pick that does answers.

mod taps;

use vellum_engine::card::{ManaCost, Part, Purpose};
use vellum_engine::{Decision, GameTable, Layout, Opt, SlotId as _, State};
use vellum_messages::Msg;

use self::taps::Due;
use super::held::{Clicked, Run, Step, Table, Want, labelled};
use super::mode::Mode;
use super::open::act_prompt;
use super::wording::counted;
use super::{ButtonId, Click, Marked, PartName, PromptView, ShapeBody};
use crate::protocol::ObjectId;
use crate::protocol::{Candidate, DecisionView, mana_text};
use crate::script::{Mark, Subject};

/// The state of a payment.
#[derive(Clone, Debug)]
pub(crate) struct Pay {
    how: How,
    /// The permanents picked to pay, in the order they were.
    picked: Vec<Pick>,
    /// Total power selected for crew. The remaining cost can reach zero before
    /// the displayed total reaches the power the selected creatures contribute.
    picked_power: i64,
    /// What the picks come to.
    now: Outlook,
    /// The whole cost, as the screen writes it.
    cost: String,
    /// The confirm button's words, `{picked}` still to fill: empty where the purpose has no
    /// such button, and the pick that pays the cost in full answers.
    confirm: Msg,
    auto: Msg,
    cancel: Option<Msg>,
    /// The payment under the chooser and the open chooser, if a source pays in two ways.
    base: PromptView,
    choosing: Option<(ObjectId, PromptView)>,
}

#[derive(Clone, Copy, Debug)]
struct Pick {
    slot: ObjectId,
    role: Option<PaymentRole>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PaymentRole {
    Improvise,
    Mana,
}

/// How the engine takes the payment.
#[derive(Clone, Debug)]
enum How {
    /// Whole: one of the plans it offers.
    Plans(Plans),
    /// One permanent at a time.
    Taps(Due),
}

/// What a set of picks comes to.
#[derive(Clone, Debug)]
pub(crate) struct Outlook {
    /// The permanents a click can add.
    eligible: Vec<ObjectId>,
    /// The permanents the default would tap beyond those picked.
    suggested: Vec<ObjectId>,
    /// What is still to pay, as the screen writes it.
    left: String,
    /// The picks pay the cost in full.
    paid: bool,
    /// The picks that pay: those of the permanents picked, and the default's for what they
    /// leave. None where the default cannot pay it.
    run: Option<Run>,
}

impl Pay {
    /// The state the payment `decision`, the open decision on `table`, opens in: nothing
    /// picked.
    pub(crate) fn open<L: Layout>(
        table: &Table<'_, L>,
        purpose: Purpose,
        decision: &DecisionView,
    ) -> Option<Pay> {
        let prompt = &decision.prompt;
        let d = table.d?;
        // When a creature can pay for more than one symbol, keep the engine's separate
        // candidate buttons so the player can choose the symbol as well as the creature.
        if purpose == Purpose::Convoke
            && super::held::options(d)
                .iter()
                .any(|opt| matches!(opt, Opt::Mana { .. } | Opt::ConvokeHybrid { .. }))
        {
            return None;
        }
        let mana = table.cost();
        let (how, now) = if prompt.part == PartName::Plan {
            let plans = Plans::of(purpose, decision, mana.clone().unwrap_or_default())?;
            let now = plans.outlook(&[])?;
            (How::Plans(plans), now)
        } else {
            let due = Due::of(table.s, table.t, d);
            if !due.is_payable() {
                return None;
            }
            let now = taps::outlook(table.s, table.t, d, &due, &[])?;
            (How::Taps(due), now)
        };
        let manual_convoke = matches!(&how, How::Taps(due) if due.manual_convoke());
        Some(Pay {
            how,
            picked: Vec::new(),
            picked_power: 0,
            now,
            cost: mana.unwrap_or_else(|| table.record.count.to_string()),
            confirm: prompt.words.confirm.clone(),
            auto: if manual_convoke {
                Msg::default()
            } else {
                prompt.words.auto.clone()
            },
            cancel: ((pays_power(purpose) || manual_convoke) && decision.cancellable)
                .then(|| prompt.words.cancel.clone()),
            base: (**prompt).clone(),
            choosing: None,
        })
    }

    /// What the picks of `picked` come to in the game `s`, at the payment's decision `d`.
    fn outlook<L: Layout>(
        &self,
        s: &State<L>,
        t: &GameTable,
        d: &Decision<L>,
        picked: &[Pick],
    ) -> Option<Outlook> {
        match &self.how {
            How::Plans(plans) => {
                let slots: Vec<_> = picked.iter().map(|pick| pick.slot).collect();
                plans.outlook(&slots)
            }
            How::Taps(due) => taps::outlook(s, t, d, due, picked),
        }
    }

    /// Takes `click`, made in the game `s` at the payment's decision `d`.
    pub(crate) fn click<L: Layout>(
        &mut self,
        s: &State<L>,
        t: &GameTable,
        d: &Decision<L>,
        click: Click,
    ) -> Clicked {
        if let Some((slot, _)) = self.choosing {
            let role = match click {
                Click::Button {
                    button: ButtonId::Option { index: 0 },
                } => PaymentRole::Improvise,
                Click::Button {
                    button: ButtonId::Option { index: 1 },
                } => PaymentRole::Mana,
                Click::Button {
                    button: ButtonId::Decline,
                } => {
                    self.choosing = None;
                    return Clicked::Changed;
                }
                _ => return Clicked::Same,
            };
            let mut picked = self.picked.clone();
            picked.push(Pick {
                slot,
                role: Some(role),
            });
            self.choosing = None;
            return self.select(s, t, d, picked);
        }
        match click {
            Click::On {
                on: Subject::Object { slot },
            } => {
                let mut picked = self.picked.clone();
                if let Some(at) = picked.iter().position(|pick| pick.slot == slot) {
                    picked.remove(at);
                } else if self.now.eligible.contains(&slot) || self.now.suggested.contains(&slot) {
                    if let How::Taps(due) = &self.how
                        && let Some(mana) = due.improvise_alternative(slot)
                        && [PaymentRole::Improvise, PaymentRole::Mana]
                            .into_iter()
                            .all(|role| {
                                picked.push(Pick {
                                    slot,
                                    role: Some(role),
                                });
                                let available = self.outlook(s, t, d, &picked).is_some();
                                picked.pop();
                                available
                            })
                    {
                        let mut prompt = act_prompt(slot);
                        let mode = Mode::improvise(slot, mana, &prompt.words.cancel);
                        mode.show(&mut prompt);
                        self.choosing = Some((slot, prompt));
                        return Clicked::Changed;
                    }
                    picked.push(Pick { slot, role: None });
                } else {
                    return Clicked::Same;
                }
                self.select(s, t, d, picked)
            }
            Click::Button {
                button: ButtonId::Auto,
            } if !self.auto.is_empty() => {
                (self.now.run.clone()).map_or(Clicked::Same, Clicked::Answers)
            }
            Click::Button {
                button: ButtonId::Confirm,
            } if !self.confirm.is_empty() && self.now.paid => {
                (self.now.run.clone()).map_or(Clicked::Same, Clicked::Answers)
            }
            _ => Clicked::Same,
        }
    }

    fn select<L: Layout>(
        &mut self,
        s: &State<L>,
        t: &GameTable,
        d: &Decision<L>,
        picked: Vec<Pick>,
    ) -> Clicked {
        let Some(now) = self.outlook(s, t, d, &picked) else {
            return Clicked::Same;
        };
        let adds = picked.len() > self.picked.len();
        if pays_power(d.prompt.purpose) {
            self.picked_power = picked
                .iter()
                .filter_map(|pick| L::Slot::from_num(pick.slot.0))
                .map(|slot| vellum_engine::Number::to_i64(s.derived(slot).power))
                .sum();
        }
        self.picked = picked;
        self.now = now;
        // Without a button to confirm it, the pick that pays the cost answers.
        match &self.now.run {
            Some(run) if adds && self.now.paid && self.confirm.is_empty() => {
                Clicked::Answers(run.clone())
            }
            _ => Clicked::Changed,
        }
    }

    pub(crate) fn show(&self, view: &mut PromptView) {
        let prompt = self
            .choosing
            .as_ref()
            .map_or(&self.base, |(_, prompt)| prompt);
        if view.purpose != prompt.purpose {
            *view = PromptView {
                revision: view.revision,
                ..prompt.clone()
            };
        }
        if self.choosing.is_some() {
            return;
        }
        let marked = |mark: Mark| {
            move |&slot: &ObjectId| Marked {
                on: Subject::Object { slot },
                mark,
            }
        };
        let eligible = (self.now.eligible.iter()).filter(|slot| !self.now.suggested.contains(slot));
        view.marks = self
            .picked
            .iter()
            .map(|pick| marked(Mark::Paying)(&pick.slot))
            .chain(self.now.suggested.iter().map(marked(Mark::Suggested)))
            .chain(eligible.map(marked(Mark::Eligible)))
            .collect();
        let confirms = !self.confirm.is_empty();
        let paid = confirms && self.now.paid;
        let ready = self.now.run.is_some();
        let auto = (!self.auto.is_empty())
            .then(|| labelled(ButtonId::Auto, self.auto.clone(), ready, ready && !paid));
        let confirm = confirms.then(|| {
            let selected = if view.is(Purpose::Crew) || view.is(Purpose::Saddle) {
                usize::try_from(self.picked_power).unwrap_or(usize::MAX)
            } else {
                self.picked.len()
            };
            labelled(
                ButtonId::Confirm,
                counted(&self.confirm, selected, 0),
                paid,
                paid,
            )
        });
        let cancel = self
            .cancel
            .as_ref()
            .map(|label| labelled(ButtonId::Cancel, label.clone(), true, false));
        view.buttons = auto.into_iter().chain(cancel).chain(confirm).collect();
        view.body = ShapeBody::Pay {
            cost: Msg::literal(self.cost.clone()),
            left: Msg::literal(self.now.left.clone()),
        };
    }
}

/// The payment plans a cost in mana offers, each by the permanents it taps
/// ([CR 601.2g](https://yawgatog.com/resources/magic-rules/#R6012g): "If the total cost
/// includes a mana payment, the player then has a chance to activate mana abilities"). The
/// engine offers the plans that differ in what they consume or leave floating (architecture
/// §10): the player picks the permanents to tap, and the plan that taps exactly those
/// answers.
#[derive(Clone, Debug)]
struct Plans {
    purpose: Purpose,
    /// Each plan: its index among the engine's, and what it taps.
    offered: Vec<(u16, Vec<ObjectId>)>,
    cost: String,
}

impl Plans {
    /// The plans `decision` offers for the mana cost `cost`, as Oracle text writes it, if
    /// they can be told apart by what they tap.
    fn of(purpose: Purpose, decision: &DecisionView, cost: String) -> Option<Plans> {
        let mut plans = Vec::new();
        for candidate in &decision.candidates {
            let Candidate::Plan { index } = candidate.option else {
                return None;
            };
            let mut taps = candidate.payments.first()?.taps.clone();
            taps.sort_unstable();
            if plans.iter().any(|(_, other)| *other == taps) {
                return None;
            }
            plans.push((index, taps));
        }
        Some(Plans {
            purpose,
            offered: plans,
            cost,
        })
    }

    /// What the picks of `picked` come to: none if no plan taps them all.
    fn outlook(&self, picked: &[ObjectId]) -> Option<Outlook> {
        let open: Vec<&(u16, Vec<ObjectId>)> = (self.offered.iter())
            .filter(|(_, taps)| picked.iter().all(|slot| taps.contains(slot)))
            .collect();
        // The plan that taps exactly what is picked; or else the default, the first that taps
        // it all: the engine lists the plan it would choose first.
        let exact = open.iter().find(|(_, taps)| taps.len() == picked.len());
        let &(index, ref default) = *exact.or(open.first())?;
        let unpicked = |slot: &&ObjectId| !picked.contains(slot);
        let suggested: Vec<ObjectId> = default.iter().filter(unpicked).copied().collect();
        let mut eligible: Vec<ObjectId> = (open.iter().flat_map(|(_, taps)| taps))
            .filter(unpicked)
            .copied()
            .collect();
        eligible.sort_unstable();
        eligible.dedup();
        // A plan is one pick that pays the whole cost: until the picks make one, all of it
        // is left.
        let plan = Step::One(Part::Plan, Want::Plan(index));
        Some(Outlook {
            eligible,
            suggested,
            left: if exact.is_some() {
                mana_text(ManaCost::default())
            } else {
                self.cost.clone()
            },
            paid: exact.is_some(),
            run: Some(Run::new(self.purpose, [plan]).continuing()),
        })
    }
}

/// Whether a payment asks for creatures with a total power, as crew's and saddle's do.
fn pays_power(purpose: Purpose) -> bool {
    matches!(purpose, Purpose::Crew | Purpose::Saddle)
}
