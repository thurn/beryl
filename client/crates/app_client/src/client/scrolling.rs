//! Routes the toolkit's scroll offsets to the flat layer or to a line of cards. Flat
//! offsets move the viewer's card boxes with their grid. Group offsets go through the
//! table's placement, which also supplies the counts at each end.

use glam::Vec2;

use super::{
    Client,
    input::{Node, ScenePoint},
};
use app_screens::screens::Screen;
use game_play::pointer::rows::scroller_of;
use game_table::table::{Scroller, Table};
use kit_base::geometry::{GroupWindow, ScrollAxis};
use kit_frame::frame::{ElementId, Role};

use kit_scene::scroll::ScrollInput;
use kit_ui::input::{Button, Key, PointerKind, PointerPhase};
use kit_ui::layout::Layer;
use kit_ui::scroll::Viewport;

mod reveal;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Element(ElementId),
    Row(Scroller),
    Tray(usize),
}

impl Client {
    fn rows_scroll(&self) -> bool {
        matches!(self.features.screen, Screen::Game | Screen::Table)
            && self.features.sheet.is_none()
            && self.features.viewer().open().is_none()
            && self.features.menu().is_none()
            && !self.features.overlay_open()
            && !self.table_frozen()
    }

    pub(super) fn scroll_pointer(&mut self, point: &ScenePoint) -> bool {
        let mut pointer = point.pointer;
        let rows = self.rows_scroll();
        let at = match pointer.phase {
            PointerPhase::Down if pointer.button == Button::Primary => {
                self.scroll_target(point, rows, None)
            }
            PointerPhase::Wheel => self.wheel_target(point, rows, &mut pointer.wheel),
            _ => None,
        };
        if pointer.phase == PointerPhase::Down
            && let Some((Target::Row(row), _)) = at
        {
            self.routes.row_focus = Some(row);
            self.layer.focus(None);
        }
        let view = |target| viewport(target, &self.layer, self.show.table(), rows);
        let ScrollInput::Claimed(update) = self.routes.scrolling.pointer(
            &pointer,
            point.drag.map(|drag| drag.direction),
            self.now,
            at,
            view,
            &self.show.table().data().pointer,
        ) else {
            return false;
        };
        if pointer.phase != PointerPhase::Wheel {
            self.suppress_press();
            self.end_control();
            self.layer.point_at(None, None);
        }
        if let Some((target, offset)) = update {
            self.apply_scroll(target, offset);
        }
        if pointer.phase == PointerPhase::Up && self.frame.reduced_motion() {
            self.prepare_scroll(self.now);
        }
        true
    }

    /// A mouse with a vertical wheel can still browse a horizontal reveal tray.
    fn wheel_target(
        &self,
        point: &ScenePoint,
        rows: bool,
        wheel: &mut Vec2,
    ) -> Option<(Target, Viewport)> {
        if let Some(target) = self.scroll_target(point, rows, Some(*wheel)) {
            return Some(target);
        }
        let turned = Vec2::new(wheel.y, 0.0);
        let target = self
            .scroll_target(point, rows, Some(turned))
            .filter(|(target, _)| matches!(target, Target::Tray(_)))?;
        *wheel = turned;
        Some(target)
    }

    fn scroll_target(
        &self,
        routed: &ScenePoint,
        rows: bool,
        wheel: Option<Vec2>,
    ) -> Option<(Target, Viewport)> {
        let pointer = &routed.pointer;
        if let Some(flat) = &routed.flat
            && let Some((id, view)) = flat.scroller
            && !(wheel.is_none() && pointer.kind == PointerKind::Mouse && flat.role == Role::Field)
        {
            return Some((Target::Element(id), view));
        }
        if !rows || routed.on_screen() {
            return None;
        }
        let table = self.show.table();
        // A card tucked in the stack at an end of a fan takes no press, so a drag that starts
        // on the stack reaches no card; it still scrolls the fan whose region it lies in.
        let tray = match routed.target.map(|target| target.node) {
            Some(Node::Tray(index)) => Some(index),
            Some(Node::Card(slot)) => table.tray_grid_index(slot),
            _ => None,
        }
        .or_else(|| table.tray_grid_at(pointer.position));
        if let Some(index) = tray
            && let Some(viewport) = table.tray_viewport(index)
            && wheel.is_none_or(|delta| {
                viewport.takes_wheel(delta, self.data().pointer.wheel_notch_points)
            })
        {
            return Some((Target::Tray(index), viewport));
        }
        let target = routed.target?;
        let Node::Card(slot) = target.node else {
            return None;
        };
        if table.in_tray(slot) {
            return None;
        }
        let row = scroller_of(target.container?)?;
        let view = row_viewport(self.show.table(), row)?;
        Some((Target::Row(row), view))
    }

    /// Scrolls the scroll area that holds the focus, or the table row last pressed, by a
    /// scrolling key. The row last pressed takes the arrows only while the focus highlight is
    /// hidden: while it shows, the arrows move the focus, and a row scrolls to follow it
    /// (`reveal_focus`). Returns whether it scrolled: an area already at its end that way leaves
    /// the key to what comes after it, such as a move to the nearest focus target.
    pub(super) fn scroll_key(&mut self, key: Key) -> bool {
        let step = self.data().pointer.scroll.key_step_points;
        let rows = self.rows_scroll();
        let update =
            self.layer
                .scroll_key(key, self.features.layer_open, step)
                .map(|(id, offset)| (Target::Element(id), offset))
                .or_else(|| {
                    let row = self.routes.row_focus.filter(|_| {
                        self.layer.focused().is_none() && rows && !self.focus_shown()
                    })?;
                    let offset = row_viewport(self.show.table(), row)?.key(key, step)?;
                    Some((Target::Row(row), offset))
                });
        let Some((target, offset)) = update else {
            return false;
        };
        let now = viewport(target, &self.layer, self.show.table(), rows);
        if now.is_some_and(|view| view.offset == offset) {
            return false;
        }
        self.routes.scrolling.cancel();
        self.apply_scroll(target, offset);
        true
    }

    /// Samples momentum before drawing. A new group in view can require script placement.
    pub(crate) fn prepare_scroll(&mut self, now: u64) {
        let rows = self.rows_scroll();
        let view = |target| viewport(target, &self.layer, self.show.table(), rows);
        if let Some((target, offset)) = self.routes.scrolling.advance(
            now,
            view,
            &self.show.table().data().pointer,
            self.frame.reduced_motion(),
        ) {
            self.apply_scroll(target, offset);
        }
    }

    fn apply_scroll(&mut self, target: Target, offset: Vec2) {
        match target {
            Target::Element(id) => {
                if self.layer.set_scroll_offset(id, offset) {
                    self.place_shown();
                }
            }
            Target::Tray(grid) => self.show.scroll_tray(grid, offset.element_sum()),
            Target::Row(row) => {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "group offsets are exact and bounded by a u16 card count"
                )]
                let first = offset.x as isize;
                if self.show.scroll_row(row, first) {
                    self.prepare_resized();
                }
            }
        }
    }
}

fn viewport(target: Target, layer: &Layer, table: &Table, rows: bool) -> Option<Viewport> {
    match target {
        Target::Element(id) => layer.scroll_viewport(id),
        Target::Row(row) if rows => row_viewport(table, row),
        Target::Tray(grid) if rows => table.tray_viewport(grid),
        Target::Row(_) | Target::Tray(_) => None,
    }
}

fn row_viewport(table: &Table, row: Scroller) -> Option<Viewport> {
    let window = table.row_window(row);
    window.scrolls().then(|| {
        Viewport::groups(GroupWindow {
            first: window.first(),
            shown: window.shown(),
            last: window.last(),
            axis: ScrollAxis::Horizontal,
        })
    })
}
