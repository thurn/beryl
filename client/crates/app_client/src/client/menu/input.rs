//! Only the active menu scope can consume the current bindings. A physical
//! press keeps its original action until the matching release. Moving the
//! focus, scrolling or interrupting the device abandons it.

use super::super::{Client, nav_input::nav_of};
use kit_frame::frame::ElementId;
use kit_scene::Reach;
use kit_scene::focus_search::{self, Direction};
use kit_scene::input::KeyResponse;
use kit_ui::element::Action;
use kit_ui::input::{
    Input, Key, KeyCode, KeyPhase, Modifiers, Nav, NavEvent, NavPhase, PadButton, PadDirection,
    PadEvent, PadStick,
};
use kit_ui::layout::FocusStop;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Key(KeyCode),
    Button(PadButton),
    Intent(Nav),
}

pub(super) struct Press {
    source: Source,
    target: Option<ElementId>,
    action: Action,
}

impl Client {
    pub(in crate::client) fn cancel_menu_press(&mut self) {
        if let Some(menu) = &mut self.features.menu
            && menu.press.take().is_some()
        {
            self.layer.point_at(None, None);
        }
    }

    fn release_menu_press(&mut self, source: Source) {
        let Some(menu) = &mut self.features.menu else {
            return;
        };
        if menu
            .press
            .as_ref()
            .is_some_and(|press| press.source == source)
            && let Some(press) = menu.press.take()
        {
            self.layer.point_at(None, None);
            if press.target.is_none()
                || (press.target == self.layer.focused()
                    && self.layer.focused_press(self.features.layer_open).as_ref()
                        == Some(&press.action))
            {
                self.dispatch(&press.action);
            }
        }
    }

    fn menu_take_focus(&mut self) {
        self.cancel_menu_press();
        self.cancel_touch();
        self.cancel_interaction();
        self.features.navigation.show();
        self.layer.show_focus(true);
    }

    fn begin_menu_press(&mut self, source: Source, target: Option<ElementId>, action: Action) {
        self.menu_take_focus();
        self.layer.point_at(None, target);
        if let Some(menu) = &mut self.features.menu {
            menu.press = Some(Press {
                source,
                target,
                action,
            });
        }
    }

    // Local tool bindings take precedence over global navigation. Other
    // Start bindings, including the old Play action, stay out of the menu.
    fn tool_shortcuts_active(&self) -> bool {
        self.menu_page() == Some(super::Page::DeveloperTools)
            && self.features.sheet.is_none()
            && !self.layer.menu_open()
    }

    pub(in crate::client) fn menu_key(&mut self, key: Key) {
        let source = Source::Key(key.code);
        if key.phase == KeyPhase::Up {
            self.release_menu_press(source);
            return;
        }
        if self.bug_open()
            && self.features.bug().card()
            && let Some(response) = self.feature_shortcut(super::super::features::BUG_REPORT, key)
        {
            if let KeyResponse::Action(action) = response {
                self.begin_menu_press(source, None, action);
            }
            return;
        }
        if self.input_tab_key(key) || self.bug_key(key) {
            return;
        }
        if self.layer.edited_id().is_some()
            && (self.layer.editing_multiline()
                || !matches!(key.code, KeyCode::ArrowUp | KeyCode::ArrowDown))
            && self.field_key(key)
        {
            return;
        }
        if self.tool_shortcuts_active()
            && let Some(id) = self.rebinds().action_for_key("start", &key, self.mac())
            && let Some(action) = self.tool_press(id)
        {
            if key.phase == KeyPhase::Down {
                self.begin_menu_press(source, None, action);
            }
            return;
        }
        let nav = self
            .rebinds()
            .action_for_key(self.nav_context(), &key, self.mac())
            .and_then(nav_of);
        if let Some(nav) = nav {
            self.menu_intent(source, nav, key.phase == KeyPhase::Repeat);
        } else if key.phase == KeyPhase::Down
            && !self.layer.menu_open()
            && self.features.sheet.is_none()
            && let Some(KeyResponse::Action(action)) = self
                .feature_shortcut("table-lobby", key)
                .or_else(|| self.feature_shortcut("start", key))
                .or_else(|| self.declared_shortcut(key, Reach::App))
        {
            self.begin_menu_press(source, None, action);
        }
    }

    pub(in crate::client) fn menu_nav(&mut self, event: &Input) {
        if matches!(event, Input::Pad(PadEvent::Disconnected)) {
            self.cancel_menu_press();
            self.cancel_controller_binding();
            return;
        }
        // The desktop host sends D-pad directions as held moves. Resolve
        // their physical bindings just like individual controller buttons.
        if let Input::Pad(PadEvent::Move(moved)) = *event
            && moved.stick == PadStick::DPad
        {
            let button = match moved.direction {
                PadDirection::Left => PadButton::DPadLeft,
                PadDirection::Right => PadButton::DPadRight,
                PadDirection::Up => PadButton::DPadUp,
                PadDirection::Down => PadButton::DPadDown,
            };
            self.menu_button(button, moved.phase);
            return;
        }
        if self.capturing_input() {
            if matches!(
                event,
                Input::Nav(NavEvent {
                    action: Nav::Cancel,
                    phase: NavPhase::Down
                })
            ) {
                self.clear_input_tab();
                self.show_screen();
            } else {
                self.input_tab_nav(event);
            }
            return;
        }
        match *event {
            Input::Nav(NavEvent { action, phase }) => {
                let source = Source::Intent(action);
                if phase == NavPhase::Up {
                    self.release_menu_press(source);
                } else {
                    self.menu_intent(source, action, phase == NavPhase::Repeat);
                }
            }
            Input::Pad(PadEvent::Up(button)) => self.menu_button(button, NavPhase::Up),
            Input::Pad(PadEvent::Down(button)) => self.menu_button(button, NavPhase::Down),
            Input::Pad(PadEvent::Move(moved)) => {
                if let Some(nav) = self.pad_action(PadEvent::Move(moved)) {
                    self.menu_intent(Source::Intent(nav), nav, moved.phase == NavPhase::Repeat);
                }
            }
            Input::Pad(PadEvent::Scroll(points)) if points.is_finite() && points != 0.0 => {
                self.menu_take_focus();
                self.scroll_stick(points);
            }
            _ => {}
        }
    }

    fn menu_button(&mut self, button: PadButton, phase: NavPhase) {
        let source = Source::Button(button);
        if phase == NavPhase::Up {
            self.release_menu_press(source);
        } else if self.capturing_input() {
            if phase == NavPhase::Down {
                self.input_tab_nav(&Input::Pad(PadEvent::Down(button)));
            }
        } else if self.tool_shortcuts_active()
            && let Some(id) = self.rebinds().action_for_button("start", button.name())
            && let Some(action) = self.tool_press(id)
        {
            if phase == NavPhase::Down {
                self.begin_menu_press(source, None, action);
            }
        } else if let Some(nav) = self.pad_action(PadEvent::Down(button)) {
            self.menu_intent(source, nav, phase == NavPhase::Repeat);
        } else if phase == NavPhase::Down
            && self.features.sheet.is_none()
            && !self.layer.menu_open()
            && let Some(action) = self
                .pad_app_action(button.name())
                .or_else(|| self.pad_manual_command(button.name()))
        {
            self.begin_menu_press(source, None, action);
        }
    }

    fn menu_intent(&mut self, source: Source, nav: Nav, repeat: bool) {
        if repeat && !matches!(nav, Nav::Up | Nav::Down | Nav::Left | Nav::Right) {
            return;
        }
        // While the host captures the frame the underlying page stays
        // visible. Its focused action must not receive the next Confirm.
        if self.bug_open() && !self.features.bug().card() {
            match nav {
                Nav::Cancel => self.cancel_report(),
                Nav::Confirm | Nav::Primary => {
                    use app_screens::screens::bug_report::{Message, whole_window};
                    let action = Action::new(Message::Whole(whole_window(self.window.size)));
                    self.begin_menu_press(source, None, action);
                }
                _ => {}
            }
            return;
        }
        // While a binding conflict is visible, Confirm takes the binding
        // and Back discards the proposal without leaving Settings.
        if self.binding_conflict() && nav != Nav::Confirm {
            if nav == Nav::Cancel {
                self.menu_take_focus();
                self.clear_input_tab();
                self.show_screen();
            }
            return;
        }
        match nav {
            Nav::Cancel if self.features.sheet == Some(app_screens::screens::Sheet::Analytics) => {
                self.cancel_menu_press();
            }
            Nav::Confirm => {
                self.reveal_layer_focus();
                if let Some(action) = self.layer.focused_press(self.features.layer_open) {
                    self.begin_menu_press(source, self.layer.focused(), action);
                }
            }
            Nav::Cancel => {
                self.menu_take_focus();
                if let Some(KeyResponse::Action(action)) = self.cancel() {
                    self.dispatch(&action);
                }
            }
            Nav::ScrollUp | Nav::ScrollDown => {
                self.menu_take_focus();
                self.scroll_page(nav == Nav::ScrollDown);
            }
            Nav::Up | Nav::Down | Nav::Left | Nav::Right | Nav::NextGroup | Nav::PreviousGroup => {
                self.menu_take_focus();
                self.move_menu(nav);
                self.reveal_layer_focus();
                if self.features.sheet.is_none() {
                    self.layer.focus_tip();
                }
            }
            Nav::Inspect | Nav::Group(_) | Nav::Primary => {}
        }
    }

    /// Keep a visible destination for Confirm after paging or using the
    /// right stick. Pointer scrolling leaves the remembered control alone.
    pub(in crate::client) fn follow_menu_scroll(&mut self, area: ElementId) {
        let Some(menu) = self.features.menu.as_ref() else {
            return;
        };
        let Some(window) = self.layer.scroll_window(area) else {
            return;
        };
        let visible = menu.stops.iter().filter(|stop| {
            stop.area.is_some_and(|(id, top)| {
                id == area && top >= window.start && top + stop.rect.height <= window.end
            })
        });
        let current = menu
            .stops
            .iter()
            .find(|stop| Some(stop.id) == self.layer.focused());
        let Some(top) = current
            .and_then(|stop| stop.area)
            .filter(|(id, _)| *id == area)
            .map(|(_, y)| y)
        else {
            return;
        };
        let closest = visible.min_by(|a, b| {
            let distance = |stop: &FocusStop| stop.area.map_or(f32::MAX, |(_, y)| (top - y).abs());
            distance(a).total_cmp(&distance(b))
        });
        if let Some(stop) = closest
            && stop
                .area
                .is_some_and(|(_, y)| (top - y).abs() > f32::EPSILON)
        {
            self.layer.focus(Some(stop.id));
        }
    }

    fn move_menu(&mut self, nav: Nav) {
        let open = self.features.layer_open;
        if self.layer.menu_open()
            || (matches!(nav, Nav::Left | Nav::Right) && self.layer.focused_slider(open).is_some())
        {
            let code = match nav {
                Nav::Up => KeyCode::ArrowUp,
                Nav::Down => KeyCode::ArrowDown,
                Nav::Left => KeyCode::ArrowLeft,
                Nav::Right => KeyCode::ArrowRight,
                _ => return,
            };
            if let Some(KeyResponse::Action(action)) = self.control_key(Key {
                code,
                phase: KeyPhase::Down,
                modifiers: Modifiers::default(),
            }) {
                self.dispatch(&action);
            }
            return;
        }
        let Some(menu) = &self.features.menu else {
            return;
        };
        let stops = &menu.stops;
        let Some(index) = stops
            .iter()
            .position(|stop| Some(stop.id) == self.layer.focused())
        else {
            if let Some(first) = stops
                .iter()
                .find(|stop| stop.area.is_some())
                .or_else(|| stops.first())
            {
                self.layer.focus(Some(first.id));
            }
            return;
        };
        let from = stops[index];
        if matches!(nav, Nav::Left | Nav::Right) {
            let direction = if nav == Nav::Left {
                Direction::Left
            } else {
                Direction::Right
            };
            self.focus_by(false, |targets, focused| {
                let target = focus_search::nearest(targets, focused, direction)?;
                let current = focused?.rect;
                let next = targets[target].rect;
                (next.y < current.y + current.height && current.y < next.y + next.height)
                    .then_some(target)
            });
            return;
        }
        let forward = matches!(nav, Nav::Down | Nav::NextGroup);
        let next = if matches!(nav, Nav::NextGroup | Nav::PreviousGroup) {
            let groups: Vec<_> = stops
                .iter()
                .enumerate()
                .filter(|(at, stop)| *at == 0 || stops[at - 1].group != stop.group)
                .map(|(at, _)| at)
                .collect();
            if groups.len() == 1 {
                Some(&stops[step(index, stops.len(), forward)])
            } else {
                // The header and footer can both be outside a named section.
                // Their order, not the shared absence of a name, distinguishes them.
                let at = groups.partition_point(|start| *start <= index) - 1;
                Some(&stops[groups[step(at, groups.len(), forward)]])
            }
        } else {
            // The lobby pins its primary action below the scroll viewport.
            // Keep it next in reading order while the header remains a separate group.
            let lobby = self.features.screen == app_screens::screens::Screen::Lobby;
            let other_row = |stop: &&FocusStop| {
                if lobby {
                    return stop.id != stops[0].id
                        && (from.area.is_some() != stop.area.is_some() || !same_row(&from, stop));
                }
                stop.area.map(|(id, _)| id) == from.area.map(|(id, _)| id) && !same_row(&from, stop)
            };
            if forward {
                stops[index + 1..].iter().find(other_row)
            } else {
                stops[..index].iter().rev().find(other_row)
            }
        };
        if let Some(stop) = next {
            self.layer.focus(Some(stop.id));
        }
    }
}

fn same_row(a: &FocusStop, b: &FocusStop) -> bool {
    a.rect.y < b.rect.y + b.rect.height && b.rect.y < a.rect.y + a.rect.height
}

fn step(index: usize, count: usize, forward: bool) -> usize {
    if forward {
        (index + 1) % count
    } else {
        (index + count - 1) % count
    }
}
