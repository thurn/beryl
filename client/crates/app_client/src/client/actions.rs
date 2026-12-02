//! Dispatches messages received from the flat layer and the client's own controls.

use super::Client;
use beryl_protocol::prompt::{ButtonId, Click};
use game_hud::hud::companion::Message;
use kit_ui::element::Action;
use kit_ui::layout::DismissMenu;

impl Client {
    /// Carries a flat-layer message to the feature that handles it.
    pub fn dispatch(&mut self, action: &Action) {
        if let Some(changed) = self.route_feature(action) {
            if changed {
                self.show_screen();
                self.wake = kit_frame::frame::Wake::Now;
            }
        } else if let Some(message) = action.downcast_ref::<Message>() {
            match *message {
                Message::Inspect(side) => self.features.companion_inspected = Some(side),
                Message::Close => self.features.companion_inspected = None,
                Message::Take { decision, index }
                    if self.features.prompts.decision() == Some(decision) =>
                {
                    self.features.companion_inspected = None;
                    self.click(Click::Button {
                        button: ButtonId::Option { index },
                    });
                }
                Message::Take { .. } => return,
            }
            self.show_screen();
            self.wake = kit_frame::frame::Wake::Now;
        } else if let Some(message) = action.downcast_ref::<game_hud::hud::emblems::Message>() {
            self.features.emblems_inspected = match *message {
                game_hud::hud::emblems::Message::Inspect(side) => Some(side),
                game_hud::hud::emblems::Message::Close => None,
            };
            self.show_screen();
            self.wake = kit_frame::frame::Wake::Now;
        } else if action.downcast_ref::<DismissMenu>().is_some() {
            self.dismiss_menu();
            self.wake = kit_frame::frame::Wake::Now;
        }
    }

    pub(super) fn set_slider(&mut self, press: &Action, rect: kit_ui::input::Rect, x: f32) {
        use app_screens::screens::{slider_level, slider_to};
        let to = kit_ui::widgets::level_at(x, rect.x, rect.width);
        if slider_level(press).is_some_and(|level| level != to)
            && let Some(action) = slider_to(press, to)
        {
            self.dispatch(&action);
        }
    }

    pub(super) fn dismiss_menu(&mut self) {
        self.close_table_menu();
    }
}
