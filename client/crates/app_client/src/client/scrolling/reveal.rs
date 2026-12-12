//! Scrolling for keyboard and controller focus. When focus moves to a target, the scroll area
//! that holds it scrolls so that the target is in view, with room for the next target beyond
//! it, since a card or control scrolled out of view is not drawn and so cannot be a focus
//! target. The scroll actions (Page Up and Page Down, and the controller's right stick) scroll
//! the scroll area that holds the focus, or the one under the pointer when nothing is shown
//! focused.
//!
//! The scroll areas are a flat layer element that scrolls (`Layer::reveal`), a line of cards on
//! the table (`Scroller`: the viewer's hand, a battlefield row or the stack), which scrolls by
//! whole groups, and a prompt tray's grid, which scrolls by points.

use glam::Vec2;

use super::{Target, row_viewport, viewport};
use crate::client::Client;
use game_play::pointer::rows::scroller_of;
use game_table::table::Scroller;
use kit_frame::frame::{ABILITY_IDS, ElementId, Place};
use kit_ui::input::{Key, KeyCode, KeyPhase, Modifiers};

impl Client {
    /// Scrolls the scroll area that holds the shown focus so that the focused thing is in
    /// view, and on the table so that the next card on either side of it is too. Does nothing
    /// while the highlight is hidden, as after the mouse moved, so that a pointer user's
    /// scrolling is left alone.
    pub(in crate::client) fn reveal_focus(&mut self) {
        let Some(focus) = self.focus().filter(|_| self.focus_shown()) else {
            return;
        };
        if focus.place == Place::Layer {
            if self.layer.reveal(focus.id) {
                self.place_shown();
            }
            return;
        }
        if !self.rows_scroll() {
            return;
        }
        let table = self.show.table();
        if let Some(grid) = slot_of(focus.id).and_then(|slot| table.tray_grid_index(slot)) {
            if let Some(offset) = self.tray_reveal(grid, focus.rect) {
                self.apply_scroll(Target::Tray(grid), offset);
            }
            return;
        }
        if let Some(row) = scroller_of(focus.place)
            && let Some(first) = self.row_reveal(row, focus.id, focus.place)
        {
            self.routes.scrolling.cancel();
            self.apply_scroll(Target::Row(row), Vec2::new(first as f32, 0.0));
        }
    }

    /// Scrolls the scroll areas that hold the flat layer's focus so that it is in view, after
    /// the layer moved it by itself, as Tab does inside a sheet.
    pub(in crate::client) fn reveal_layer_focus(&mut self) {
        if let Some(id) = self.layer.focused()
            && self.layer.reveal(id)
        {
            self.place_shown();
        }
    }

    /// The offset that shows the card drawn at `rect` whole inside tray grid `grid`, with a
    /// card's length of room on each side where the grid has room for three, or `None` when
    /// it needs no scroll.
    fn tray_reveal(&self, grid: usize, rect: kit_base::geometry::Rect) -> Option<Vec2> {
        let table = self.show.table();
        let view = table.tray_viewport(grid)?;
        let clip = table.tray_clip_rect(grid)?;
        let along = if view.axes().x > 0.0 {
            Vec2::X
        } else {
            Vec2::Y
        };
        let span = |x: f32, y: f32, width: f32, height: f32| {
            let start = Vec2::new(x, y).dot(along);
            (start, start + Vec2::new(width, height).dot(along))
        };
        let (start, end) = span(rect.x, rect.y, rect.width, rect.height);
        let (low, high) = span(clip.x, clip.y, clip.width, clip.height);
        let length = end - start;
        let room = if high - low >= 3.0 * length {
            length
        } else {
            0.0
        };
        let (start, end) = (start - room, end + room);
        let delta = if start < low {
            start - low
        } else if end > high {
            end - high
        } else {
            return None;
        };
        let offset = view.clamp(view.offset + along * delta);
        (offset != view.offset).then_some(offset)
    }

    /// The first group `row` should show so that the focused target, drawn as element `id` at
    /// `place`, has a target of the same line drawn on each side of it while the line has
    /// cards off that end, or `None` when it needs no scroll. A line that fits, as a crowded
    /// battlefield row drawn as one pile does, never scrolls.
    fn row_reveal(&self, row: Scroller, id: ElementId, place: Place) -> Option<usize> {
        let window = self.show.table().row_window(row);
        if !window.scrolls() {
            return None;
        }
        // The targets of the line in the order they are drawn along it. The cards a press
        // treats as one, such as a creature and the aura under it, are one target, as they are
        // one group of the line.
        let mut line: Vec<(Vec2, bool)> = (self.focus_targets().iter())
            .filter(|target| scroller_of(target.place) == Some(row))
            .map(|target| {
                let centre = Vec2::new(
                    target.rect.x + target.rect.width / 2.0,
                    target.rect.y + target.rect.height / 2.0,
                );
                (centre, target.id == id && target.place == place)
            })
            .collect();
        let spread = |axis: Vec2| {
            let along = line.iter().map(|(centre, _)| centre.dot(axis));
            along.clone().fold(f32::MIN, f32::max) - along.fold(f32::MAX, f32::min)
        };
        let axis = if spread(Vec2::Y) > spread(Vec2::X) {
            Vec2::Y
        } else {
            Vec2::X
        };
        line.sort_by(|a, b| a.0.dot(axis).total_cmp(&b.0.dot(axis)));
        let at = line.iter().position(|(_, focused)| *focused)?;
        let first = window.first();
        if at == 0 && window.before() > 0 {
            return Some(first.saturating_sub(1));
        }
        if at + 1 == line.len() && window.after() > 0 {
            return Some(window.clamp(isize::try_from(first + 1).unwrap_or(isize::MAX)));
        }
        None
    }

    /// The scroll area that holds the shown focus, or with nothing shown focused the one under
    /// the pointer.
    fn scroll_area(&self) -> Option<Target> {
        if self.menu_location().is_some() {
            let area = self
                .layer
                .focused()
                .and_then(|id| self.layer.scroll_area(id));
            if self.layer.menu_open() {
                return area.map(|(id, _)| Target::Element(id));
            }
            return self
                .layer
                .screen_element(app_screens::screens::start::menu::BODY)
                .or_else(|| area.map(|(id, _)| id))
                .map(Target::Element);
        }
        let rows = self.rows_scroll();
        let table = self.show.table();
        if let Some(focus) = self.focus().filter(|_| self.focus_shown()) {
            if focus.place == Place::Layer {
                return (self.layer.scroll_area(focus.id)).map(|(id, _)| Target::Element(id));
            }
            if !rows {
                return None;
            }
            if let Some(grid) = slot_of(focus.id).and_then(|slot| table.tray_grid_index(slot)) {
                return Some(Target::Tray(grid));
            }
            let row = scroller_of(focus.place)?;
            return row_viewport(table, row).map(|_| Target::Row(row));
        }
        let point = self.mouse()?;
        let open = self.features.layer_open;
        let notch = self.data().pointer.wheel_notch_points;
        if let Some((id, _)) = self.layer.scroll_target_at(point, open, None, notch) {
            return Some(Target::Element(id));
        }
        if !rows {
            return None;
        }
        let index = kit_scene::hit::hit(&self.frame, point)?;
        let element = self.frame.resolved.get(index as usize)?;
        if let Some(grid) = slot_of(element.id).and_then(|slot| table.tray_grid_index(slot)) {
            return Some(Target::Tray(grid));
        }
        let row = scroller_of(element.place)?;
        row_viewport(table, row).map(|_| Target::Row(row))
    }

    /// The scroll actions: scrolls the scroll area that holds the focus (`scroll_area`) a page
    /// toward its end when `down`, else toward its start, as Page Down and Page Up do. Returns
    /// whether it scrolled.
    pub(in crate::client) fn scroll_page(&mut self, down: bool) -> bool {
        let key = Key {
            code: if down {
                KeyCode::PageDown
            } else {
                KeyCode::PageUp
            },
            phase: KeyPhase::Down,
            modifiers: Modifiers::default(),
        };
        let step = self.data().pointer.scroll.key_step_points;
        self.scroll_area_to(|view| view.key(key, step))
    }

    /// The controller's right stick: scrolls the scroll area that holds the focus by `points`,
    /// toward its end when positive. A line of cards scrolls a group for each key step of
    /// travel, keeping what is left over for the next stick event.
    pub(in crate::client) fn scroll_stick(&mut self, points: f32) -> bool {
        let step = self.data().pointer.scroll.key_step_points;
        let mut carried = self.features.navigation.stick;
        let scrolled = self.scroll_area_to(|view| {
            let along = if view.axes().y > 0.0 {
                Vec2::Y
            } else {
                Vec2::X
            };
            let travel = if view.is_grouped() {
                carried += points / step;
                let groups = carried.trunc();
                carried -= groups;
                groups
            } else {
                points
            };
            Some(view.clamp(view.offset + along * travel))
        });
        self.features.navigation.stick = carried;
        scrolled
    }

    /// Scrolls the scroll area that holds the focus to the offset `to` gives for its viewport.
    /// Returns whether the offset changed.
    fn scroll_area_to(
        &mut self,
        to: impl FnOnce(kit_ui::scroll::Viewport) -> Option<Vec2>,
    ) -> bool {
        let Some(target) = self.scroll_area() else {
            return false;
        };
        let rows = self.rows_scroll();
        let Some(view) = viewport(target, &self.layer, self.show.table(), rows) else {
            return false;
        };
        let Some(offset) = to(view).filter(|offset| *offset != view.offset) else {
            return false;
        };
        self.routes.scrolling.cancel();
        self.apply_scroll(target, offset);
        if self.menu_location().is_some()
            && let Target::Element(id) = target
        {
            self.follow_menu_scroll(id);
        }
        true
    }
}

/// The table slot a scene element's id stands for: a card's element id is its slot.
fn slot_of(id: ElementId) -> Option<usize> {
    (id.0 < ABILITY_IDS)
        .then(|| usize::try_from(id.0).ok())
        .flatten()
}
