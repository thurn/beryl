//! The combo shortcuts the open priority offers (`DecisionView::combos`). One that runs until
//! the game is won starts at its button's press. One that runs a chosen number of times first
//! asks "How many times?" with the number prompt's stepper: the router puts a number prompt of
//! its own in the priority's place, which the session never sees, until the player confirms a
//! count or cancels back to the priority.

use game_play::play::Show;
use vellum_messages::Msg;
use vellum_protocol::ipc::ComboRequest;
use vellum_protocol::prompt::{
    ButtonId, ButtonKind, Click, PartName, PromptButton, PromptView, Purpose, ShapeBody,
};

use super::Router;

/// The count a combo shortcut asks for, standing in place of the priority `priority`.
pub(super) struct Counting {
    offer: u16,
    priority: PromptView,
}

/// What a click did to the count a combo shortcut asks for.
pub enum Counted {
    /// It stepped the count or went back to the priority, and goes no further.
    Kept,
    /// It confirmed the count: the session runs the combo so many times.
    Run(ComboRequest),
}

impl Router {
    /// Whether the open prompt is the count a combo shortcut asks for.
    #[must_use]
    pub fn counting(&self) -> bool {
        self.counting.is_some()
    }

    /// Claims the start of the open decision's combo numbered `offer` that runs until the game
    /// ends. The session ignores the count of such a combo.
    pub fn run_combo(&mut self, offer: u16) -> Option<ComboRequest> {
        if self.counting.is_some() {
            return None;
        }
        let decision = self.begin_decision_action(self.decision()?)?;
        Some(ComboRequest {
            decision,
            offer,
            count: 0,
        })
    }

    /// Asks how many times to run the open decision's combo numbered `offer`, from 1 to `max`,
    /// starting at `default`. Returns whether the question opened.
    pub fn ask_combo_count(
        &mut self,
        offer: u16,
        (default, max): (u32, u32),
        views: usize,
        show: &Show,
    ) -> bool {
        let Some((decision, priority)) = self.prompt.clone().filter(|_| self.counting.is_none())
        else {
            return false;
        };
        let value = default.clamp(1, max.max(1));
        let button = |id, label, caption, primary| PromptButton {
            id,
            label,
            caption,
            enabled: true,
            primary,
            kind: ButtonKind::Other,
        };
        // The stepper of an X, with its value on the confirming button between the steps of
        // one and of five, which suits a count that can run to many thousands. A `values` of
        // one entry under `range_max` is the least value the stepper steps down to.
        let count = PromptView {
            revision: priority.revision,
            purpose: Purpose::X,
            part: PartName::Count,
            title: Msg::hud_combo_times(),
            subtitle: Msg::default(),
            words: priority.words.clone(),
            count: None,
            about: Vec::new(),
            from: None,
            marks: Vec::new(),
            unmarked_clicks: Vec::new(),
            previews: Vec::new(),
            buttons: vec![
                button(ButtonId::Confirm, Msg::prompt_done(), times(value), true),
                button(
                    ButtonId::Cancel,
                    Msg::prompt_cancel(),
                    Msg::default(),
                    false,
                ),
            ],
            body: ShapeBody::Number {
                values: vec![1],
                range_max: Some(u64::from(max.max(1))),
                value: u64::from(value),
                detail: None,
                symbols: Vec::new(),
            },
        };
        self.counting = Some(Counting { offer, priority });
        self.set_prompt(Some((decision, count)), views, show);
        true
    }

    /// Takes a click on the count a combo shortcut asks for, or none while no count is asked.
    pub fn combo_click(&mut self, click: Click, views: usize, show: &Show) -> Option<Counted> {
        let counting = self.counting.as_ref()?;
        let (decision, count) = self.prompt.clone()?;
        let ShapeBody::Number {
            value, range_max, ..
        } = count.body
        else {
            return Some(Counted::Kept);
        };
        match click {
            Click::Number { n, .. } => {
                let mut count = count;
                let n = n.clamp(1, range_max.unwrap_or(1));
                if let ShapeBody::Number { value, .. } = &mut count.body {
                    *value = n;
                }
                for button in &mut count.buttons {
                    if button.id == ButtonId::Confirm {
                        button.caption = times(u32::try_from(n).unwrap_or(u32::MAX));
                    }
                }
                self.set_prompt(Some((decision, count)), views, show);
            }
            Click::Button {
                button: ButtonId::Confirm,
            } => {
                let offer = counting.offer;
                let decision = self.begin_decision_action(decision)?;
                return Some(Counted::Run(ComboRequest {
                    decision,
                    offer,
                    count: u32::try_from(value).unwrap_or(u32::MAX),
                }));
            }
            Click::Button {
                button: ButtonId::Cancel,
            } if self.decision_action.is_none() => {
                let priority = self.counting.take().map(|counting| counting.priority);
                self.set_prompt(priority.map(|priority| (decision, priority)), views, show);
            }
            _ => {}
        }
        Some(Counted::Kept)
    }
}

/// What the stepper's button says under "Done": how many times the combo runs.
fn times(count: u32) -> Msg {
    Msg::hud_combo_count(i64::from(count))
}
