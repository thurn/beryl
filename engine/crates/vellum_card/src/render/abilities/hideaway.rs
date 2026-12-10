//! Hideaway's keyword line ([CR 702.75a]), with Oracle's reminder text.
//!
//! [CR 702.75a]: https://yawgatog.com/resources/magic-rules/#R70275a

use super::{Ability, Ctx};
use crate::render::words::number;

impl Ctx {
    /// "Hideaway 4 (When this land enters, look at the top four cards of your library, exile
    /// one face down, then put the rest on the bottom in a random order.)", naming the face as
    /// the rest of its text does, of the ability [`Ability::hideaway`] makes.
    pub(super) fn hideaway_line(&self, ability: &Ability, reminder: bool) -> Option<String> {
        let n = ability.hideaway_count()?;
        Some(if reminder {
            format!(
                "Hideaway {n} (When {} enters, look at the top {} cards of your library, exile \
                 one face down, then put the rest on the bottom in a random order.)",
                self.this,
                number(n)
            )
        } else {
            format!("Hideaway {n}")
        })
    }
}
