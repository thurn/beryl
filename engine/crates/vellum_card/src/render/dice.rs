//! Die rolls and their results tables.

use super::Ctx;
use crate::effect::{Effect, Roll};

impl Ctx {
    /// "Roll a d20." and then its results table a row to a line, as the card prints it:
    /// "1—9 | Draw a card." (see CR 706.3a), with "N+" for a row with no upper end.
    pub(super) fn roll_die(&mut self, roll: Roll) -> String {
        let Roll {
            player,
            sides,
            results,
        } = roll;
        let mut text = self.clause(*player, ("roll", "rolls"), |_| format!("a d{sides}"));
        if results.is_empty() {
            return text;
        }
        text.push('.');
        for row in results {
            let range = match (row.low, row.high) {
                (low, u8::MAX) => format!("{low}+"),
                (low, high) if low == high => low.to_string(),
                (low, high) => format!("{low}\u{2014}{high}"),
            };
            let effect = super::abilities::sentences(&self.effect(&Effect::Sequence(row.effect)));
            for part in ["\n", &range, " | ", &effect] {
                text.push_str(part);
            }
        }
        text
    }
}
