//! Connects the report's messages and paused clock to the table and input routing.

use super::features::BUG_REPORT;
use super::{Client, input::ScenePoint};
use app_screens::screens::Sheet;
use app_screens::screens::bug_report::{BugStage, Message, whole_window};
use kit_frame::frame::Wake;
use kit_scene::input::KeyResponse;
use kit_ui::input::{Button, Key, KeyCode, KeyPhase, Modifiers, PointerPhase};

impl Client {
    /// Whether the bug report is open.
    pub(super) fn bug_open(&self) -> bool {
        self.features.sheet == Some(Sheet::BugReport)
    }

    /// Whether the table's floats (life totals, pile counts, notices and the gear) show.
    /// The report captures the frozen table. Consent comes before play,
    /// so the life totals and gear must wait with the opening hand.
    pub(super) fn table_shown(&self) -> bool {
        matches!(self.features.sheet, None | Some(Sheet::BugReport))
    }

    /// Whether the prompt's marks and the screen show as the table stands: as they stood when
    /// the report froze it, while it is open.
    pub(super) fn table_open(&self) -> bool {
        if self.bug_open() {
            self.features.bug().screen_open
        } else {
            self.features.layer_open
        }
    }

    /// Whether the report froze the table while a script played, so that the screen's prompt,
    /// which waits for the table, was not drawn. The rest of the screen, such as the life orbs
    /// and the step icons, still shows under the report, as it did in the frozen frame
    /// (`table_open`). Such a screen takes no keys while the report is open.
    pub(super) fn bug_froze_closed_screen(&self) -> bool {
        self.bug_open() && !self.features.bug().screen_open
    }

    /// Opens `sheet` over the screen, or closes the open one. Opening the bug report freezes
    /// the table and asks the host for its picture; closing it lets the table play on. Cmd+B
    /// while the report is open does nothing.
    pub(super) fn set_sheet(&mut self, sheet: Option<Sheet>) {
        if self.change_sheet(sheet) {
            self.show_screen();
        }
    }

    /// Changes the route before the caller composes the new screen. The Analytics prompt
    /// only closes: no other sheet takes its place before it is answered.
    pub(super) fn change_sheet(&mut self, sheet: Option<Sheet>) -> bool {
        let was = self.bug_open();
        let opening = sheet == Some(Sheet::BugReport);
        let asking = self.features.sheet == Some(Sheet::Analytics);
        if (was && opening) || (asking && sheet.is_some()) {
            return false;
        }
        if was {
            self.cancel_menu_press();
            self.update_bug(&Message::Closed(self.now));
            self.layer.focus(None);
            self.features.bug_inspected = None;
        }
        self.features.sheet = sheet;
        // Closing or changing the sheet resets the settings confirmation.
        self.features.reset_sheet();
        self.features.input_tab.clear();
        if opening {
            self.features.bug_inspected = self.hovered_slot();
            // The menu records the opener just before mounting the report.
            if self.menu_location().is_none() {
                self.layer.focus(None);
            }
            self.update_bug(&Message::Opened {
                now: self.now,
                screen_open: self.features.layer_open,
                menu: self.menu_location().is_some(),
            });
        }
        true
    }

    /// Advances report capture or dismissal and returns the paused table clock.
    pub(super) fn bug_frame(&mut self, now: u64) -> u64 {
        if self.bug_open()
            && self.update_bug(&Message::Tick {
                now,
                window: whole_window(self.window.size),
            })
        {
            self.show_screen();
        }
        self.features.bug().table_time(now)
    }

    /// When the next frame is needed for the table, whose time is `table`, and for the report:
    /// at once while the picture is being taken, never for a frozen table, and when "Saved"
    /// closes.
    pub(super) fn bug_wake(&self, table: u64) -> Wake {
        if !self.bug_open() {
            return match self.show.wake(table) {
                Wake::At(at) => Wake::At(self.features.bug().frame_time(at)),
                wake => wake,
            };
        }
        self.features.bug().wake()
    }

    /// When the next thing that waits for a time acts, with nothing animating: the bug report's
    /// own (`bug_wake`), a tooltip waiting for the pointer to rest, a finger held still or
    /// waiting to pick a card up, and the word a refused click put under a permanent going.
    pub(super) fn timed_wake(&self, table: u64) -> Wake {
        let wake = self.bug_wake(table).or_at(self.layer.tip_due());
        let flip = if self.bug_open() {
            None
        } else {
            self.features
                .opening
                .spin_due()
                .map(|at| self.features.bug().frame_time(at))
        };
        wake.or_at(self.gesture_due())
            .or_at(self.features.inspector().notice_until())
            .or_at(flip)
            .or_at(self.update_notice_due())
    }

    /// A pointer event while the report is open: nothing reaches the table. While a region is
    /// being chosen, a drag outside the tools draws it, and a release chooses it (a click, the
    /// whole window); otherwise the pointer presses the report's controls.
    pub(super) fn bug_point(&mut self, point: &ScenePoint) {
        match self.features.bug().stage {
            BugStage::Capturing { .. } => return,
            BugStage::Select { .. } => {
                if !self.drag_region(point) {
                    self.press_flat(point);
                }
            }
            _ => {
                if !self.scroll_pointer(point) {
                    self.press_flat(point);
                }
            }
        }
        self.hover_flat(point);
    }

    /// Draws or chooses the region `pointer` drags out, unless it went down on a tool.
    /// Returns whether it did.
    fn drag_region(&mut self, point: &ScenePoint) -> bool {
        let pointer = &point.pointer;
        if pointer.phase == PointerPhase::Down
            && pointer.button == Button::Primary
            && point
                .flat
                .as_ref()
                .is_some_and(|target| target.press.is_some())
        {
            return false;
        }
        if !self.update_bug(&Message::Drag {
            pointer: *pointer,
            window: whole_window(self.window.size),
        }) {
            return false;
        }
        self.show_screen();
        true
    }

    pub(super) fn cancel_report(&mut self) {
        if self.update_bug(&Message::Options) {
            self.show_screen();
        } else {
            self.set_sheet(None);
        }
    }

    /// A key while the report is open. Escape closes it. While the picture is taken or a region
    /// chosen, Space or Return takes the whole window and every other key is swallowed. While
    /// the bug is described, Cmd+Return submits, Tab and Return move the focus and press as
    /// usual, the description field takes what it types, and every other key is swallowed, so
    /// that none reaches the screen under the report. Returns whether the key means nothing
    /// else.
    pub(super) fn bug_key(&mut self, key: Key) -> bool {
        if !self.bug_open() {
            return false;
        }
        let first = key.phase == KeyPhase::Down;
        if key.code == KeyCode::Escape {
            if first {
                self.cancel_report();
            }
            return true;
        }
        if self.features.bug().card() {
            return false;
        }
        match self.features.bug().stage {
            BugStage::Options => false,
            BugStage::Capturing { .. } | BugStage::Select { .. } => {
                let plain = key.modifiers == Modifiers::default();
                if first
                    && plain
                    && matches!(key.code, KeyCode::Space | KeyCode::Enter)
                    && self.update_bug(&Message::Whole(whole_window(self.window.size)))
                {
                    self.show_screen();
                }
                true
            }
            BugStage::Describe { .. } => {
                // The report's own keys (Cmd+Return saves it) come first.
                if let Some(response) = self.feature_shortcut(BUG_REPORT, key) {
                    if let KeyResponse::Action(action) = response {
                        self.dispatch(&action);
                    }
                    return true;
                }
                if self.layer.edited_id().is_some() && key.code != KeyCode::Tab {
                    self.field_key(key);
                    return true;
                }
                match key.code {
                    KeyCode::Tab => self
                        .layer
                        .move_focus(!key.modifiers.shift, self.features.layer_open),
                    KeyCode::Enter if first => {
                        if let Some(press) = self.layer.focused_press(self.features.layer_open) {
                            self.dispatch(&press);
                        }
                    }
                    _ => {
                        self.scroll_key(key);
                    }
                }
                true
            }
            BugStage::Saved { .. } => true,
        }
    }
}
