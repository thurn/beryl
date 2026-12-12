//! Rebinding actions from the Settings sheet's Input tab: capturing a key or controller button,
//! confirming conflicts before taking a binding from another action in the same context, and
//! restoring the defaults.

use app_screens::screens::settings::{InputTabState, describe_binding};
use game_manual::manual::bindings::{Bindings, binding_for};
use game_manual::manual::commands;
use kit_scene::rebinds::{BindingAction, Device, Rebinds};
use kit_ui::input::{Input as DeviceInput, Key, KeyCode, KeyPhase, PadButton, PadEvent};
use vellum_messages::Msg;

use super::Client;
use crate::command::Request;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Target {
    action: String,
    device: Device,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Conflict {
    target: Target,
    input: String,
}

/// Capture, pending conflict, and status notice for the Input tab.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct InputTab {
    capture: Option<Target>,
    conflict: Option<Conflict>,
    notice: Option<String>,
    notice_for: Option<String>,
}

impl InputTab {
    pub(super) fn capturing(&self) -> bool {
        self.capture.is_some()
    }

    pub(super) fn clear(&mut self) -> bool {
        let had = self.capture.is_some() || self.conflict.is_some() || self.notice.is_some();
        self.capture = None;
        self.conflict = None;
        self.notice = None;
        self.notice_for = None;
        had
    }

    pub(super) fn view_state(&self) -> InputTabState {
        InputTabState {
            capture: self
                .capture
                .as_ref()
                .map(|target| (target.action.clone(), target.device)),
            conflict: self
                .conflict
                .as_ref()
                .map(|conflict| (conflict.target.action.clone(), conflict.target.device)),
            notice: self.notice.clone(),
            notice_for: self.notice_for.clone(),
        }
    }
}

impl Client {
    /// Whether the Input tab is waiting for a key or controller button press to bind.
    pub(super) fn capturing_input(&self) -> bool {
        self.features.input_tab.capturing()
    }

    pub(super) fn binding_conflict(&self) -> bool {
        self.features.input_tab.conflict.is_some()
    }

    /// A disconnected controller cannot complete a capture or confirm
    /// a conflict. Leave a keyboard capture alone.
    pub(super) fn cancel_controller_binding(&mut self) {
        let tab = &self.features.input_tab;
        let target = tab
            .capture
            .as_ref()
            .or_else(|| tab.conflict.as_ref().map(|conflict| &conflict.target));
        if target.is_some_and(|target| target.device == Device::Controller) {
            self.clear_input_tab();
            self.show_screen();
        }
    }

    /// Clears capture, pending conflict and notice when leaving the Input tab or closing settings.
    pub(super) fn clear_input_tab(&mut self) -> bool {
        self.features.input_tab.clear()
    }

    /// Pressing an Input tab cell either confirms its pending conflict or enters capture for it.
    pub(super) fn press_input_cell(&mut self, action: String, device: Device) -> bool {
        let target = Target { action, device };
        if self
            .features
            .input_tab
            .conflict
            .as_ref()
            .is_some_and(|conflict| conflict.target == target)
            && let Some(conflict) = self.features.input_tab.conflict.take()
        {
            self.commit_input_binding(&conflict.target, &conflict.input);
            return true;
        }
        self.clear_input_tab();
        self.features.input_tab.capture = Some(target);
        true
    }

    /// Restores every input action's keyboard and controller defaults, saves settings, and shows
    /// a notice.
    pub(super) fn reset_input_bindings(&mut self) -> bool {
        let mut rebinds =
            Rebinds::from_overrides(&self.data().input.actions, self.settings.input.clone());
        rebinds.reset();
        self.settings.input = rebinds.into_overrides();
        self.requests
            .push_back(Request::SaveSettings(self.settings.clone()));
        self.clear_input_tab();
        self.features.input_tab.notice =
            Some(self.words().format(&Msg::screen_input_reset_notice()));
        true
    }

    /// Takes a key while the Input tab is capturing: Escape leaves capture unchanged, a named key
    /// binds when capturing a keyboard cell, and every other key is eaten so nothing else acts on
    /// it.
    pub(super) fn input_tab_key(&mut self, key: Key) -> bool {
        let Some(target) = self.features.input_tab.capture.clone() else {
            return false;
        };
        if key.phase != KeyPhase::Down {
            return true;
        }
        if key.code == KeyCode::Escape {
            self.features.input_tab.capture = None;
            self.show_screen();
            return true;
        }
        if target.device != Device::Keyboard {
            return true;
        }
        let Some(binding) = binding_for(&key, self.mac()) else {
            return true;
        };
        self.apply_captured_input(target, binding);
        true
    }

    /// Takes controller and navigation events while the Input tab is capturing: B (`East`) leaves
    /// capture unchanged, any other button binds when capturing a controller cell, and every other
    /// event is eaten so nothing else acts on it.
    pub(super) fn input_tab_nav(&mut self, event: &DeviceInput) -> bool {
        let Some(target) = self.features.input_tab.capture.clone() else {
            return false;
        };
        if let DeviceInput::Pad(PadEvent::Down(button)) = *event {
            if button == PadButton::East {
                self.features.input_tab.capture = None;
                self.show_screen();
                return true;
            }
            if target.device == Device::Controller {
                self.apply_captured_input(target, button.name().to_owned());
            }
        }
        true
    }

    fn apply_captured_input(&mut self, target: Target, binding: String) {
        let mac = self.mac();
        let owner_label = if let Some(context) = self
            .data()
            .input
            .actions
            .iter()
            .find(|action| action.id == target.action)
            .map(|action| action.context.clone())
        {
            let rebinds = self.rebinds();
            rebinds
                .owner(&context, target.device, &binding, mac)
                .filter(|owner| *owner != target.action)
                .and_then(|owner| self.input_action_label(owner))
        } else if let Some((_, command)) = commands::command(&target.action) {
            let bindings = Bindings::from_input(&self.settings.input);
            bindings
                .owner(command.context(), target.device, &binding, mac)
                .filter(|owner| *owner != target.action)
                .and_then(|owner| self.input_action_label(owner))
        } else {
            self.features.input_tab.capture = None;
            self.show_screen();
            return;
        };
        if let Some(owner_label) = owner_label {
            let shown = describe_binding(self.words(), target.device, &binding, mac)
                .unwrap_or_else(|| binding.clone());
            let notice = self.words().format(&Msg::screen_input_conflict(
                owner_label.as_str(),
                shown.as_str(),
            ));
            self.features.input_tab.capture = None;
            self.features.input_tab.notice_for = Some(target.action.clone());
            self.features.input_tab.conflict = Some(Conflict {
                target,
                input: binding,
            });
            self.features.input_tab.notice = Some(notice);
            self.show_screen();
            return;
        }
        self.commit_input_binding(&target, &binding);
        self.show_screen();
    }

    fn commit_input_binding(&mut self, target: &Target, binding: &str) {
        let mac = self.mac();
        let displaced = if self
            .data()
            .input
            .actions
            .iter()
            .any(|action| action.id == target.action)
        {
            let mut rebinds =
                Rebinds::from_overrides(&self.data().input.actions, self.settings.input.clone());
            let displaced = rebinds.bind(&target.action, target.device, binding, mac);
            self.settings.input = rebinds.into_overrides();
            displaced
        } else if let Some((_, command)) = commands::command(&target.action) {
            let mut bindings = Bindings::from_input(&self.settings.input);
            let displaced = bindings.bind_device(command, target.device, binding, mac);
            self.settings.input = bindings.into_input();
            displaced
        } else {
            return;
        };
        self.requests
            .push_back(Request::SaveSettings(self.settings.clone()));
        let label = displaced
            .as_deref()
            .and_then(|owner| self.input_action_label(owner));
        let notice = self.words().format(
            &label
                .as_deref()
                .map_or_else(Msg::screen_input_saved, Msg::screen_input_lost),
        );
        self.features.input_tab.capture = None;
        self.features.input_tab.conflict = None;
        self.features.input_tab.notice_for = Some(target.action.clone());
        self.features.input_tab.notice = Some(notice);
    }

    fn input_action_label(&self, id: &str) -> Option<String> {
        self.data()
            .input
            .actions
            .iter()
            .find(|action| action.id == id)
            .map(|action| action.label.clone())
            .or_else(|| commands::command(id).map(|(_, command)| command.label_text(self.words())))
    }
}
