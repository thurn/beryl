//! The controller-only policy of the autoplayer: the same plan as the navigation-only policy
//! (`nav::Navigator`), delivered as the controller events the desktop host sends instead of
//! `Nav` events. Each navigation action is turned into a button through the default bindings
//! that `input.json` holds, read from the loaded data rather than written here, so a changed
//! default changes what the run presses.
//!
//! - A move is a d-pad direction, or a left-stick direction every other time.
//! - A group is reached with the shoulder buttons, since no default button jumps to a numbered
//!   group: next group is pressed until focus is on the wanted group.
//! - Every cancel is followed by a right-stick scroll down and back up.
//! - The controller connects before the first event. Once `DISCONNECT_AFTER` ticks have passed
//!   it disconnects the first time a card is picked up (`StateBits::HELD`), or after
//!   `DISCONNECT_BY` ticks if none has been, and connects again `RECONNECT_AFTER` ticks later,
//!   so the game is finished across a disconnect that happens with the card still in the hand.

use app_client::Client;
use kit_base::data::input::Input as Bindings;
use kit_frame::frame::StateBits;
use kit_scene::targets::Group;
use kit_ui::input::{Nav, PadButton, PadDirection, PadEvent, PadStick};

use super::actions::Action;
use super::nav::Navigator;

/// The tick after which the controller disconnects when a card is picked up.
const DISCONNECT_AFTER: usize = 30;
/// The tick at which it disconnects even if no card has been picked up.
const DISCONNECT_BY: usize = 400;
/// How many ticks the controller stays away.
const RECONNECT_AFTER: usize = 3;
/// How many shoulder presses are tried to reach a group before the plan moves on.
const GROUP_TRIES: usize = 8;
/// The distance a right-stick scroll event moves, in logical points.
const SCROLL: f32 = 40.0;

/// The controller's state in a run.
pub(super) struct Pad {
    buttons: Vec<(&'static str, Option<PadButton>)>,
    navigator: Navigator,
    tick: usize,
    /// The tick at which the controller was disconnected, while it is away.
    away: Option<usize>,
    gone: bool,
    /// An action the plan gave that is waiting for focus to reach its group.
    waiting: Option<Nav>,
    tries: usize,
    /// How many moves have been made, to alternate the d-pad and the left stick.
    moves: usize,
    scrolls: Vec<Action>,
}

impl Pad {
    pub(super) fn new(bindings: &Bindings) -> Self {
        let find = |id: &str| {
            let name = (bindings.actions.iter())
                .find(|action| action.id == id)
                .and_then(|action| action.button.as_deref());
            name.and_then(|name| PadButton::ALL.into_iter().find(|b| b.name() == name))
        };
        let buttons = [
            "move_up",
            "move_down",
            "move_left",
            "move_right",
            "confirm",
            "cancel",
            "inspect",
            "primary",
            "next_group",
            "previous_group",
        ]
        .map(|id| (id, find(id)))
        .to_vec();
        Self {
            buttons,
            navigator: Navigator::default(),
            tick: 0,
            away: None,
            gone: false,
            waiting: None,
            tries: 0,
            moves: 0,
            scrolls: Vec::new(),
        }
    }

    fn button(&self, id: &str) -> PadButton {
        (self.buttons.iter())
            .find(|(name, _)| *name == id)
            .and_then(|(_, button)| *button)
            .unwrap_or_else(|| panic!("input.json gives {id} no default button"))
    }

    /// The next controller action of the run.
    pub(super) fn next(&mut self, client: &Client) -> Action {
        let tick = self.tick;
        self.tick += 1;
        if tick == 0 {
            return Action::Pad(PadEvent::Connected);
        }
        if let Some(action) = self.scrolls.pop() {
            return action;
        }
        if let Some(at) = self.away {
            if tick >= at + RECONNECT_AFTER {
                self.away = None;
                return Action::Pad(PadEvent::Connected);
            }
            // Nothing arrives while the controller is away.
            return Action::Wait;
        }
        let held = held(client);
        if !self.gone && tick >= DISCONNECT_AFTER && (held || tick >= DISCONNECT_BY) {
            self.gone = true;
            self.away = Some(tick);
            return Action::Disconnect { held };
        }
        let nav = self
            .waiting
            .take()
            .unwrap_or_else(|| self.navigator.next(client));
        self.deliver(nav, client)
    }

    fn deliver(&mut self, nav: Nav, client: &Client) -> Action {
        let press = |button| Action::PadPress(button);
        match nav {
            Nav::Up | Nav::Down | Nav::Left | Nav::Right => {
                let (id, direction) = match nav {
                    Nav::Up => ("move_up", PadDirection::Up),
                    Nav::Down => ("move_down", PadDirection::Down),
                    Nav::Left => ("move_left", PadDirection::Left),
                    _ => ("move_right", PadDirection::Right),
                };
                // The default move buttons are the d-pad's, which the host sends as directions.
                let button = self.button(id);
                assert!(
                    button.name().starts_with("dpad_"),
                    "{id} is on {}",
                    button.name()
                );
                self.moves += 1;
                let stick = if self.moves.is_multiple_of(2) {
                    PadStick::LeftStick
                } else {
                    PadStick::DPad
                };
                Action::PadMove(stick, direction)
            }
            Nav::Confirm => press(self.button("confirm")),
            Nav::Inspect => press(self.button("inspect")),
            Nav::Primary => press(self.button("primary")),
            Nav::NextGroup => press(self.button("next_group")),
            Nav::PreviousGroup => press(self.button("previous_group")),
            Nav::Cancel => {
                self.scrolls.push(Action::Pad(PadEvent::Scroll(-SCROLL)));
                self.scrolls.push(Action::Pad(PadEvent::Scroll(SCROLL)));
                press(self.button("cancel"))
            }
            Nav::Group(number) => {
                let wanted = Group::Table(number);
                let there = client.focus().and_then(|focus| focus.group) == Some(wanted);
                // A group with no target, such as the hand while a prompt covers the table,
                // cannot be reached, so the plan goes on without it.
                let exists = (client.focus_targets().iter()).any(|target| target.group == wanted);
                if there || !exists || self.tries >= GROUP_TRIES {
                    self.tries = 0;
                    let next = self.navigator.next(client);
                    return self.deliver(next, client);
                }
                self.tries += 1;
                self.waiting = Some(nav);
                press(self.button("next_group"))
            }
            Nav::ScrollUp | Nav::ScrollDown => Action::Wait,
        }
    }
}

/// Whether a card is drawn as held in the client's latest frame.
fn held(client: &Client) -> bool {
    (client.last_frame().resolved.iter()).any(|element| element.state.has(StateBits::HELD))
}
