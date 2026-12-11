//! A battlefield row, the viewer's hand or the stack, scrolling under the pointer as the show
//! plays scripts over it (docs/vellum-3d.md, "Objects and placement"). A scroll changes where
//! the line's cards rest, so
//! the show works out every resting place again and compiles every script not yet ended again,
//! as it does when the window changes shape. A script that moves a card out of view then moves
//! it from the nearer end of the row, where placement rests it.

use super::Show;
use game_table::table::Scroller;
use vellum_protocol::GameUpdate;
use vellum_protocol::protocol::Side;

impl Show {
    /// Scrolls `row` so that the first group in view is `first`, or as near to it as the row's
    /// ends allow. Returns whether the row scrolled; a row that fits never does.
    pub fn scroll_row(&mut self, row: Scroller, first: isize) -> bool {
        if self.table.row_window(row).scroll_target(first).is_none() {
            return false;
        }
        // A partially compiled script still holds resting places from before the scroll.
        self.complete();
        let scrolled = self.table.scroll_row(row, first);
        debug_assert!(
            scrolled,
            "compiling a script does not change the table's row window"
        );
        self.relayout(self.table.camera().window);
        true
    }

    /// Focuses the phone pager on the opponent `side` by hand (`table::focus`), lays the table
    /// out again and compiles every script not yet ended again, as a scroll does. Returns
    /// whether the focus changed.
    pub fn choose_focus(&mut self, side: Side) -> bool {
        let turn = self.latest().map_or(0, |update| update.view.turn.number);
        if self
            .table
            .layout()
            .pager
            .is_none_or(|pager| pager.focus == side)
        {
            return false;
        }
        self.complete();
        let changed = self.table.choose_focus(side, turn);
        self.relayout(self.table.camera().window);
        changed
    }

    /// Lays the table out again before `update` is compiled for it, when it seats a new number
    /// of players or the phone pager's focus follows the game to another opponent.
    pub(super) fn follow(&mut self, update: &GameUpdate) {
        // The fields `before_next` reads, borrowed apart from the table.
        let before = (self.waiting.back().map(|waiting| &*waiting.update))
            .or((self.playing.as_ref()).and_then(|playing| playing.update.as_deref()))
            .or(self.shown.as_deref())
            .map(|update| &update.view);
        if self.table.follow(before, &update.view) {
            self.complete();
            self.relayout(self.table.camera().window);
        }
    }

    /// Takes the time of the frame about to be drawn, at which a slide that waits for it
    /// begins. The client calls it before `frame`.
    pub fn advance_slide(&mut self, now: u64) {
        self.table.advance_slide(now);
    }
}
