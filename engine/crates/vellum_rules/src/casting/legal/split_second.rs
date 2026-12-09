//! Split second: while a spell with it is on the stack, players can't cast spells or activate
//! abilities that aren't mana abilities.
//!
//! Under [CR 702.61a], "Split second is a static ability that functions only while the spell with
//! split second is on the stack. “Split second” means “As long as this spell is on the stack,
//! players can't cast other spells or activate abilities that aren't mana abilities.”"
//!
//! Under [CR 702.61b], "Players may activate mana abilities and take special actions while a spell
//! with split second is on the stack. Triggered abilities trigger and are put on the stack as
//! normal while a spell with split second is on the stack."
//!
//! Under [CR 702.61c], "Multiple instances of split second on the same spell are redundant."
//!
//! The priority decision and the responses the search considers leave out every cast and every
//! activated ability while [`locks`] holds. Mana abilities and special actions are offered by
//! other parts of the priority decision, which this module does not touch, and a triggered
//! ability is put on the stack as usual. An effect that would let a player cast a spell while it
//! resolves offers nothing while [`locks`] holds.
//!
//! Implements: CR 702.61
//!
//! [CR 702.61a]: https://yawgatog.com/resources/magic-rules/#R70261a
//! [CR 702.61b]: https://yawgatog.com/resources/magic-rules/#R70261b
//! [CR 702.61c]: https://yawgatog.com/resources/magic-rules/#R70261c

use crate::layout::Layout;
use crate::state::{StackItem, State};
use crate::table::{Capability, GameTable};

/// Whether a spell with split second is on the stack, a copy of one included, so that no
/// player may cast a spell or activate an ability that isn't a mana ability (see the module's
/// [CR 702.61a]). One test of the game's table in a game with no split-second card.
///
/// [CR 702.61a]: https://yawgatog.com/resources/magic-rules/#R70261a
#[inline]
pub(crate) fn locks<L: Layout>(s: &State<L>, t: &GameTable) -> bool {
    t.can(Capability::StackStatics) && locked(s, t)
}

/// [`locks`] in a game with a split-second card: walks the spells on the stack and reads each
/// one's abilities, which a spell keeps as it was cast or copied.
#[cold]
#[inline(never)]
pub(crate) fn locked<L: Layout>(s: &State<L>, t: &GameTable) -> bool {
    s.stack().iter().any(|entry| {
        let StackItem::Spell { object, .. } = entry.item else {
            return false;
        };
        s.abilities(t, object.slot).any(|(_, ability)| {
            let found = ability.is_split_second();
            // Scenario coverage records the spell's split second that locked the game.
            #[cfg(debug_assertions)]
            if found {
                crate::coverage::hit(ability);
            }
            found
        })
    })
}
