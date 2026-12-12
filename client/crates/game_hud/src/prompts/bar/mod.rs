//! The prompt bar and the buttons the game offers outside of a shape's controls.

mod browser;
mod combo;
mod graveyards;
mod heading;
mod question;
mod title;
mod view;

use kit_scene::{Context, Feature};
use kit_ui::element::{Element, holder};
use vellum_protocol::prompt::ButtonId;

use super::feature::{Command, Details, Inputs, ViewKey};

pub use kit_ui::widgets::{captioned, captioned_dock, dock_sized};
pub use title::title;
pub use view::{OPPONENTS_TURN, draws_phase, turn_action};
pub(super) use {
    heading::{action_button, fit_heading_above_opponent},
    question::subtitle,
};

/// The extra controls a prompt adds to the bar and their estimated size in logical points.
pub(super) struct Controls {
    pub element: Element,
    pub size: (f32, f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    Button(ButtonId),
    Undo,
    ToggleBrowser,
    /// Starts the combo shortcut the open decision offers under this number.
    Combo(u16),
}

pub struct PromptBar;

impl Feature for PromptBar {
    const SOURCE: &'static str = file!();

    type State = ();
    type Message = Message;
    type Inputs<'a> = Inputs<'a>;
    type ViewKey = ViewKey;
    type Command = Command;
    type Request = std::convert::Infallible;

    fn update(
        (): &mut (),
        message: &Message,
        context: &mut Context<'_, Command, Self::Request>,
    ) -> bool {
        context.command(match *message {
            Message::Button(button) => {
                Command::Click(vellum_protocol::prompt::Click::Button { button })
            }
            Message::Undo => Command::Undo,
            Message::ToggleBrowser => Command::ToggleBrowser,
            Message::Combo(offer) => Command::Combo(offer),
        });
        false
    }

    fn view_key((): &(), inputs: &Inputs<'_>) -> ViewKey {
        let view = inputs.hud.view;
        let (candidates, cancellable) = super::candidates::bar_details(&inputs.hud);
        let details = Details::Bar {
            browser_hidden: inputs.hud.browser_hidden,
            acting_for: view.is_some_and(acting_for),
            opponent_acts: view.is_some_and(opponent_acts),
            shared: view.map(|view| view.shared.is_some()),
            turn: view.map(|view| (view.turn.active, view.turn.step)),
            in_hand: (view.zip(inputs.hud.prompt))
                .is_some_and(|(view, prompt)| heading::picks_in_hand(prompt, view)),
            mode_faces: inputs
                .hud
                .prompt
                .and_then(|prompt| {
                    let selection = super::modal_selection(prompt)?;
                    Some(super::mode::modal_faces(prompt, selection, &inputs.hud))
                })
                .unwrap_or_default(),
            candidates,
            cancellable,
            stops_right: question::stops_right(inputs.hud.profile),
            log_open: inputs.hud.log_open,
            combos: (inputs.hud.prompt)
                .map(|prompt| combo::offers(prompt, &inputs.hud))
                .unwrap_or_default(),
        };
        ViewKey::new(inputs, details)
    }

    fn view((): &(), inputs: Inputs<'_>) -> Element {
        let hud = &inputs.hud;
        if let Some(prompt) = hud.prompt {
            if hud.browser_hidden {
                browser::battlefield(prompt, hud)
            } else {
                view::bar(prompt, hud, super::number::stepper(prompt, hud))
                    .children(browser::toggle(prompt, hud))
                    .children(graveyards::tabs(prompt, hud))
            }
        } else {
            view::waiting(hud).unwrap_or_else(holder)
        }
    }
}

/// The bar has a view while the player can answer or the opponent acts.
#[must_use]
pub fn appears(input: &crate::hud::HudIn<'_>) -> bool {
    input.prompt.is_some() || input.view.is_some_and(opponent_acts)
}

fn opponent_acts(view: &vellum_protocol::PlayerView) -> bool {
    match view.status {
        vellum_protocol::protocol::Status::Thinking => true,
        vellum_protocol::protocol::Status::Playing => {
            view.turn.active == vellum_protocol::protocol::Side::OPPONENT
        }
        _ => false,
    }
}

pub(super) fn acting_for(view: &vellum_protocol::PlayerView) -> bool {
    matches!(&view.status, vellum_protocol::protocol::Status::Deciding { decision } if decision.acting_for.is_some())
}
