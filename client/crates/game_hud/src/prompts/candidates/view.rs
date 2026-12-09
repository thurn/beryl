//! Buttons for an unheld (`ShapeBody::Candidates`) prompt, drawn in the prompt bar.

use vellum_protocol::prompt::{PromptView, ShapeBody};
use vellum_protocol::protocol::{CandidateIndex, DecisionView, Status};

use super::Message;
use crate::hud::HudIn;

pub(super) use crate::prompts::feature::bar_only as view;

/// One button drawn in the prompt bar for an unheld (`ShapeBody::Candidates`) decision.
pub(in crate::prompts) struct CandidateButton {
    pub label: String,
    pub primary: bool,
    pub message: Message,
}

fn unheld_decision<'a>(prompt: &PromptView, input: &'a HudIn<'_>) -> Option<&'a DecisionView> {
    if prompt.body != ShapeBody::Candidates || !prompt.buttons.is_empty() {
        return None;
    }
    let Status::Deciding { decision } = &input.view?.status else {
        return None;
    };
    (!decision.candidates.is_empty()).then_some(decision)
}

/// Candidate labels and whether Cancel is offered, for `PromptBar`'s view key.
pub(in crate::prompts) fn bar_details(input: &HudIn<'_>) -> (Vec<String>, bool) {
    let Some(prompt) = input.prompt else {
        return (Vec::new(), false);
    };
    let Some(decision) = unheld_decision(prompt, input) else {
        return (Vec::new(), false);
    };
    let labels = decision
        .candidates
        .iter()
        .map(|candidate| input.words.format(&candidate.label))
        .collect();
    (labels, decision.cancellable)
}

/// The buttons the prompt bar draws for an unheld (`ShapeBody::Candidates`) decision:
/// the first candidate (the engine's default payment plan) is primary, any remaining
/// candidates follow as secondary buttons, and Cancel is added when `decision.cancellable`.
pub(in crate::prompts) fn bar_buttons(
    prompt: &PromptView,
    input: &HudIn<'_>,
) -> Option<Vec<CandidateButton>> {
    let decision = unheld_decision(prompt, input)?;
    let mut out = Vec::with_capacity(decision.candidates.len() + usize::from(decision.cancellable));
    for (index, candidate) in decision.candidates.iter().enumerate() {
        let Ok(index) = u16::try_from(index) else {
            break;
        };
        out.push(CandidateButton {
            label: input.words.format(&candidate.label),
            primary: index == 0,
            message: Message::Choose(CandidateIndex(index)),
        });
    }
    if decision.cancellable {
        let label = input.words.format(&prompt.words.cancel);
        out.push(CandidateButton {
            label: if label.is_empty() {
                "Cancel".to_owned()
            } else {
                label
            },
            primary: false,
            message: Message::Cancel,
        });
    }
    Some(out)
}
