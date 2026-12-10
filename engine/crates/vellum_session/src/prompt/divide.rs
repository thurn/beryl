//! The divide shape: an amount given out among recipients, a share each.
//!
//! [CR 601.2d](https://yawgatog.com/resources/magic-rules/#R6012d): "If the spell requires
//! the player to divide or distribute an effect (such as damage or counters) among one or
//! more targets, the player announces the division. Each of these targets must receive at
//! least one of whatever is being divided."
//!
//! Each decision offers the possible shares of the next recipient. The last recipient gets
//! the rest. If only the minimum remains for each recipient, those shares are forced too.
//!
//! The prompt opens with the least share on each recipient, sets a share at a click that
//! names its number, and confirms once nothing is left to give. Each recipient is marked as
//! the target it is, the viewer's own apart from another's, so the screen draws the arrow to
//! it that the spell will have once it is cast (UI Conventions, exception 4).

use vellum_engine::Layout;
use vellum_engine::card::{Part, Purpose};
use vellum_messages::Msg;

use super::held::{Clicked, Run, Step, Table, Want, labelled};
use super::{ButtonId, Click, Marked, PromptView, ShapeBody, Share};
use crate::protocol::{Candidate, DecisionView, Side};
use crate::script::{Mark, Subject};

/// The state of a prompt of the divide shape.
#[derive(Clone, Debug)]
pub(crate) struct Divide {
    purpose: Purpose,
    /// What there is to give out among the recipients.
    total: u64,
    /// The least a recipient may be given.
    least: u64,
    /// Each recipient and its share, in the order the engine asks for them.
    shares: Vec<Share>,
    /// The recipients the viewer controls.
    friendly: Vec<Subject>,
    confirm: Msg,
}

impl Divide {
    /// The state the divide prompt for `purpose` of `decision` opens in. What there is to
    /// give out is read from the shares the first recipient is offered: the most it may take
    /// leaves each of the others the least.
    pub(crate) fn open<L: Layout>(
        table: &Table<'_, L>,
        purpose: Purpose,
        decision: &DecisionView,
    ) -> Option<Divide> {
        let prompt = &decision.prompt;
        let yours = |on| match on {
            Subject::Object { slot } => table
                .object(slot)
                .is_some_and(|object| object.controller == Side::YOU),
            Subject::Player { player } => player == Side::YOU,
            Subject::Ability { .. } => false,
        };
        let offered = (decision.candidates.iter()).filter_map(|c| match c.option {
            Candidate::Number { n } => Some(n),
            _ => None,
        });
        let (least, most) = (offered.clone().min()?, offered.max()?);
        let (total, shares) = if let ShapeBody::Divide { total, shares, .. } = &prompt.body {
            (*total, shares.clone())
        } else {
            let others = u64::try_from(prompt.about.len().checked_sub(1)?).ok()?;
            let total = most.checked_add(least.checked_mul(others)?)?;
            let shares = prompt
                .about
                .iter()
                .map(|&slot| Share {
                    on: Subject::Object { slot },
                    amount: least,
                })
                .collect();
            (total, shares)
        };
        let friendly = shares
            .iter()
            .map(|share| share.on)
            .filter(|&on| yours(on))
            .collect();
        Some(Divide {
            purpose,
            total,
            least,
            shares,
            friendly,
            confirm: prompt.words.confirm.clone(),
        })
    }

    /// How much is not yet given out.
    fn left(&self) -> u64 {
        let given: u64 = self.shares.iter().map(|share| share.amount).sum();
        self.total - given
    }

    pub(crate) fn click(&mut self, click: Click) -> Clicked {
        match click {
            Click::Number { n, on: Some(on) } => {
                let left = self.left();
                let Some(share) = self.shares.iter_mut().find(|share| share.on == on) else {
                    return Clicked::Same;
                };
                // A share takes no more than its own and what is left.
                if n == share.amount || n < self.least || n > share.amount + left {
                    return Clicked::Same;
                }
                share.amount = n;
                Clicked::Changed
            }
            Click::Button {
                button: ButtonId::Confirm,
            } if self.left() == 0 => Clicked::Answers(self.run()),
            _ => Clicked::Same,
        }
    }

    /// Answers only the shares for which the engine offers a choice.
    fn run(&self) -> Run {
        let mut remaining = self.total;
        let steps = self.shares.iter().enumerate().map_while(|(index, share)| {
            let targets = u64::try_from(self.shares.len() - index).ok()?;
            if index > 0
                && (targets == 1
                    || self
                        .least
                        .checked_mul(targets)
                        .is_some_and(|min| remaining == min))
            {
                return None;
            }
            remaining -= share.amount;
            Some(Step::One(Part::Pick, Want::Number(share.amount)))
        });
        Run::new(self.purpose, steps)
    }

    /// Writes the state into `view`: each recipient marked as a target, and its share.
    pub(crate) fn show(&self, view: &mut PromptView) {
        let given = self.left() == 0;
        view.marks = (self.shares.iter())
            .map(|share| Marked {
                on: share.on,
                mark: if self.friendly.contains(&share.on) {
                    Mark::FriendlyTarget
                } else {
                    Mark::HostileTarget
                },
            })
            .collect();
        view.buttons = vec![labelled(
            ButtonId::Confirm,
            self.confirm.clone(),
            given,
            given,
        )];
        view.body = ShapeBody::Divide {
            total: self.total,
            left: self.left(),
            shares: self.shares.clone(),
        };
    }
}
