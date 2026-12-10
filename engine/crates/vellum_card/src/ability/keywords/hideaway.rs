//! Hideaway ([CR 702.75a]): a triggered ability that hides one of the top cards of its
//! controller's library face down in exile, linked to its permanent, for another of that
//! permanent's abilities to play.
//!
//! [CR 702.75a]: https://yawgatog.com/resources/magic-rules/#R70275a

use crate::effect::{Amount, Effect, LibraryOrder, LibraryRest, Players, Taken};
use crate::trigger::Trigger;

use super::Ability;

/// The largest N of [`Ability::hideaway`]: no printed card's is above 5.
pub const HIDEAWAY_MOST: u8 = 10;

/// Hideaway's effects, by N: "look at the top N cards of your library. Exile one of them face
/// down and put the rest on the bottom of your library in a random order." A const fn cannot
/// make a static of its argument, so each N has its entry here; the entry at 0 is never used.
static HIDEAWAY: [Effect; HIDEAWAY_MOST as usize + 1] = {
    const fn dig(n: u8) -> Effect {
        Effect::Dig {
            player: Players::You,
            look: Amount::Fixed(n),
            take: Taken::ExileFaceDown,
            top: 0,
            top_optional: false,
            rest: LibraryRest::Bottom(LibraryOrder::Random),
        }
    }
    let mut effects = [dig(0); HIDEAWAY_MOST as usize + 1];
    let mut n: u8 = 1;
    while n <= HIDEAWAY_MOST {
        effects[n as usize] = dig(n);
        n += 1;
    }
    effects
};

impl Ability {
    /// Hideaway N ([CR 702.75a]): "“Hideaway N” means “When this permanent enters, look at the
    /// top N cards of your library. Exile one of them face down and put the rest on the bottom
    /// of your library in a random order. The exiled card gains ‘Any player who has controlled
    /// the permanent that exiled this card may look at this card in the exile zone.’”" The
    /// card exiled is linked to the permanent ([`crate::Objects::ExiledWithThis`]), which its
    /// other ability plays ([`crate::CastFace::Played`]). N runs from 1 to [`HIDEAWAY_MOST`]; a
    /// larger N fails to build. Older cards with hideaway also enter tapped by errata
    /// ([CR 702.75b]), which their faces say with a replacement of their own. Shelldock Isle,
    /// Mosswort Bridge, Windbrisk Heights and Fight Rigging have it.
    ///
    /// [CR 702.75a]: https://yawgatog.com/resources/magic-rules/#R70275a
    /// [CR 702.75b]: https://yawgatog.com/resources/magic-rules/#R70275b
    pub const fn hideaway(n: u8) -> Ability {
        assert!(n >= 1 && n <= HIDEAWAY_MOST, "hideaway runs from 1 to 10");
        Ability::triggered(&Trigger::ENTERS).effect(&HIDEAWAY[n as usize])
    }

    /// The N of a hideaway ability ([`Ability::hideaway`]), or `None` for any other.
    pub fn hideaway_count(&self) -> Option<u8> {
        let crate::Behavior::Data(effect) = self.body() else {
            return None;
        };
        let n = HIDEAWAY.iter().position(|e| std::ptr::eq(e, effect))?;
        let n = u8::try_from(n).ok().filter(|&n| n >= 1)?;
        self.trigger()
            .is_some_and(|trigger| trigger.is_this(crate::trigger::TriggerEvent::Enters))
            .then_some(n)
    }
}
