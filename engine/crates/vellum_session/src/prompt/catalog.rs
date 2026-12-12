//! The catalog shape: one entry of a list, chosen and then confirmed.
//!
//! A decision of the shape offers a number for each entry (`Opt::Number`, the entry's number
//! in its catalog), and the prompt lists the entries in the decision's order under the names
//! its candidates are labeled with ("Red", "Goblin", "Another card").

use vellum_engine::card::{ChosenKind, ManaColor, Purpose};
use vellum_engine::chosen::ChosenValue;
use vellum_engine::layout::Queue;
use vellum_engine::{Layout, Opt};
use vellum_messages::Msg;
use vellum_protocol::prompt::ManaSelection;

use super::held::{Clicked, Run, Step, Table, labelled, options};
use super::{ButtonId, Click, PromptView, ShapeBody};
use crate::prompt::wording::counted;
use crate::protocol::{Candidate, DecisionView, Mana};

/// The state of a prompt of the catalog shape.
#[derive(Clone, Debug)]
pub(crate) struct Catalog {
    purpose: Purpose,
    /// Each entry's name and its candidate.
    entries: Vec<(Msg, u16)>,
    /// The entry chosen, by its place among `entries`.
    chosen: Option<u16>,
    /// The candidate that declines an optional mana choice.
    decline: Option<u16>,
    mana: Option<ManaSelection>,
    /// The confirm button's words, `{picked}` still to fill.
    confirm: Msg,
}

impl Catalog {
    /// The state the catalog prompt for `purpose` of `decision` opens in: nothing chosen.
    pub(crate) fn open<L: Layout>(
        table: &Table<'_, L>,
        decision: &DecisionView,
    ) -> Option<Catalog> {
        let purpose = table.record.purpose;
        let mana = if purpose == Purpose::ManaColor {
            Some(mana_selection(table)?)
        } else {
            None
        };
        let entries: Vec<(Msg, u16)> = (decision.candidates.iter().enumerate())
            .filter_map(|(i, candidate)| {
                let is_entry = matches!(candidate.option, Candidate::Number { .. })
                    || (mana.is_some() && matches!(candidate.option, Candidate::Mana { .. }))
                    || (matches!(purpose, Purpose::Wish | Purpose::Companion)
                        && candidate.option == Candidate::Done);
                if !is_entry {
                    return None;
                }
                Some((candidate.label.clone(), u16::try_from(i).ok()?))
            })
            .collect();
        let decline = if mana.is_some() {
            decision
                .candidates
                .iter()
                .position(|candidate| candidate.option == Candidate::Done)
                .and_then(|index| u16::try_from(index).ok())
        } else {
            None
        };
        (!entries.is_empty()).then(|| Catalog {
            purpose,
            entries,
            chosen: None,
            decline,
            mana,
            confirm: decision.prompt.words.confirm.clone(),
        })
    }

    pub(crate) fn click(&mut self, click: Click) -> Clicked {
        match (click, self.chosen) {
            (
                Click::Button {
                    button: ButtonId::Decline,
                },
                _,
            ) => self.decline.map_or(Clicked::Same, |candidate| {
                Clicked::Answers(Run::new(self.purpose, [Step::Index(candidate)]))
            }),
            (Click::Entry { index }, _) if self.mana.is_some() => self
                .entries
                .get(usize::from(index))
                .map_or(Clicked::Same, |&(_, candidate)| {
                    Clicked::Answers(Run::new(self.purpose, [Step::Index(candidate)]))
                }),
            (Click::Entry { index }, chosen)
                if usize::from(index) < self.entries.len() && chosen != Some(index) =>
            {
                self.chosen = Some(index);
                Clicked::Changed
            }
            (
                Click::Button {
                    button: ButtonId::Confirm,
                },
                Some(chosen),
            ) => {
                let (_, candidate) = self.entries[usize::from(chosen)];
                Clicked::Answers(Run::new(self.purpose, [Step::Index(candidate)]))
            }
            _ => Clicked::Same,
        }
    }

    /// Writes the state into `view`. Nothing is marked: the entries are not on the table.
    pub(crate) fn show(&self, view: &mut PromptView) {
        view.marks.clear();
        view.buttons.clear();
        if self.mana.is_none() {
            let chosen = self.chosen.is_some();
            let label = counted(&self.confirm, usize::from(chosen), 0);
            view.buttons
                .push(labelled(ButtonId::Confirm, label, chosen, chosen));
        }
        if self.decline.is_some() {
            view.buttons.push(labelled(
                ButtonId::Decline,
                Msg::prompt_decline(),
                true,
                false,
            ));
        }
        view.body = ShapeBody::Catalog {
            entries: (self.entries.iter())
                .map(|(name, _)| name.clone())
                .collect(),
            chosen: self.chosen,
            mana: self.mana.clone(),
        };
    }
}

/// Reads only the viewer's current mana options and any preceding choices in this run.
fn mana_selection<L: Layout>(table: &Table<'_, L>) -> Option<ManaSelection> {
    let d = table.d?;
    let choices = options(d)
        .into_iter()
        .filter(|opt| *opt != Opt::Done)
        .map(mana_kind)
        .collect::<Option<Vec<_>>>()?;
    let total = table.record.count;
    // A single-color effect can produce several mana without a distribution to track.
    let left = table.record.most;
    let mut picked = Vec::new();
    if total > 1
        && left != 0
        && let Some(paused) = table.s.pending().paused()
    {
        // A resolving combination asks consecutive questions with the same choices in the
        // same order. Only the last total - left answers belong to this player's combination.
        let records: Vec<_> = paused.answers().collect();
        let used = usize::from(total.saturating_sub(left));
        picked.extend(
            records[records.len().saturating_sub(used)..]
                .iter()
                .filter_map(|&index| choices.get(Into::<usize>::into(index)).copied()),
        );
    }
    Some(ManaSelection {
        choices,
        picked,
        remaining: (left != 0 && (total > 1 || left > 1))
            .then_some(u8::try_from(left).unwrap_or(u8::MAX)),
    })
}

fn mana_kind<L: Layout>(opt: Opt<L>) -> Option<Mana> {
    let kind = match opt {
        Opt::Mana { color, .. } => color,
        Opt::Number(n) => {
            let ChosenValue::Color(colors) = ChosenValue::<L>::of_number(
                ChosenKind::Color,
                vellum_engine::UnsignedNumber::to_u8_saturating(n),
            )?
            else {
                return None;
            };
            ManaColor::ALL[colors.0.trailing_zeros() as usize]
        }
        _ => return None,
    };
    Some(kind.into())
}
