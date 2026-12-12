//! One source of where the pointer is, for everything that reads the pointer's position to
//! decide what is hovered: the enlarged card, the hand card that lifts, aim arrows, the payment
//! suggestion and the manual table's keys that act on the hovered card. While the keyboard
//! focus highlight shows, that position is the focused thing's press point (`Focus::press`);
//! otherwise it is the mouse. Confirm and Inspect act on the focused thing as a click and a
//! secondary click on it do.
//!
//! Confirm sends its press and release to `Client::point`, the path real pointer events take
//! after `point_hiding_focus`, so that it does exactly what a click there does and does not
//! hide the highlight as a real mouse press does.

use glam::Vec2;
use kit_frame::frame::{Place, Wake};
use kit_scene::input::Target;
use kit_ui::element::Action;
use kit_ui::input::{Button, Modifiers, Pointer, PointerKind, PointerPhase};
use vellum_protocol::protocol::ObjectId;

use super::super::Client;
use super::{Node, ScenePoint};
use app_screens::screens::Screen;
use game_hud::hud::inspector::Message;

impl Client {
    /// Where a card picked up by Confirm is held (`super::super::pickup`), else the focused
    /// thing's press point while the focus highlight shows.
    fn focus_point(&self) -> Option<Vec2> {
        self.pickup_point().or_else(|| {
            (self.focus())
                .filter(|_| self.focus_shown())
                .map(|focus| focus.press)
        })
    }

    /// Where the pointer is for the readers of hover: the focused thing's press point while
    /// the focus highlight shows, and the mouse otherwise.
    pub(in crate::client) fn pointer_position(&self) -> Option<Vec2> {
        self.focus_point().or_else(|| self.mouse())
    }

    /// The press of the flat control at the pointer position: the focused control's while the
    /// focus highlight shows, else that of the control under `point`, the pointer event being
    /// taken, while it hovers.
    pub(in crate::client) fn press_at_pointer<'a>(
        &'a self,
        point: Option<&'a ScenePoint>,
    ) -> Option<&'a Action> {
        match self.focus().filter(|_| self.focus_shown()) {
            Some(focus) if focus.place == Place::Layer => self.layer.press_of(focus.id),
            Some(_) => None,
            None => point
                .filter(|point| point.hovering())
                .and_then(ScenePoint::action),
        }
    }

    /// The pile whose count shows in the frame about to be built: the one the last hit test
    /// found, if the pointer position, which a move key may have changed since, is still on it
    /// (`Pointer::pile_still_hovered`). While the bug report is open the table keeps the
    /// position it had when the report opened, as in `point_hover`.
    pub(in crate::client) fn hovered_pile(&mut self) -> Option<usize> {
        let point = if self.bug_open() {
            self.show.pointer().position()
        } else {
            self.pointer_position()
        };
        self.show
            .pointer()
            .pile_still_hovered(&mut self.frame, point)
    }

    /// Finds what the pointer position is over in the frame just drawn (`Show::point`). While
    /// the bug report is open the table keeps the position it had when the report opened.
    pub(in crate::client) fn point_hover(&mut self, table_now: u64) -> bool {
        // The menu layer already marked the pointer's target. The table would
        // mark the focused control as hovered even after switching devices.
        if self.menu_location().is_some() {
            return false;
        }
        if !self.bug_open() {
            let focus = self.focus_point();
            self.show.pointer_mut().follow(focus);
        }
        self.show.point(&mut self.frame, table_now)
    }

    /// Brings what follows the pointer position, but is not found again each frame, up to date
    /// after the focus moved while its highlight shows: the payment suggestion. While it is
    /// hidden the mouse's next event does that.
    pub(in crate::client) fn follow_focus(&mut self) {
        if self.focus_shown() {
            self.suggest_payment(None);
        }
    }

    /// Presses the focused thing as a primary click at its press point does, showing the
    /// focus highlight first as every navigation event does. Does nothing with no focus.
    pub fn confirm(&mut self) {
        self.show_focus();
        let Some(position) = self.focus_point() else {
            return;
        };
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            self.point(Pointer {
                id: 0,
                kind: PointerKind::Mouse,
                phase,
                position,
                button: Button::Primary,
                wheel: Vec2::ZERO,
                modifiers: Modifiers::default(),
            });
        }
        self.wake = Wake::Now;
    }

    /// Shows the focused card enlarged, or hides it if it is shown, as a secondary click on it
    /// does; on a focused life orb with protection, shows or hides that protection's details.
    /// Either shows at once, with no wait for the pointer to rest.
    pub fn inspect_focused(&mut self) {
        self.show_focus();
        let Some(at) = self.focus_point() else {
            return;
        };
        if self.features.screen != Screen::Game || self.features.sheet.is_some() {
            return;
        }
        let (target, _, _) = self.pointer_scene().pick(at, None, None);
        if let Some(Target {
            node: Node::Card(slot),
            ..
        }) = target
            && let Ok(slot) = u16::try_from(slot)
        {
            self.toggle_pin(ObjectId(slot));
        } else {
            let view = self.show.shown().map(|update| &update.view);
            let side = super::super::inspect::protected_orb_at(view, self.show.table(), at);
            let held = self.routes.held_protection;
            self.routes.held_protection = side.filter(|&side| held != Some(side));
        }
        self.wake = Wake::Now;
    }

    /// Shows the card in `slot` enlarged until it is pinned again, or hides it if it is the
    /// one shown.
    pub(in crate::client) fn toggle_pin(&mut self, slot: ObjectId) {
        let next = (self.features.inspector().pinned_slot() != Some(slot)).then_some(slot);
        self.features.inspect(&Message::Pin(next));
    }
}
