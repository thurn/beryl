//! Keywords whose permanent makes a choice about other permanents as it enters, or as its
//! enters trigger resolves: devour and exploit. Fabricate names the Servo token, which this
//! crate cannot see, so its builder is `fabricate` in `vellum_card_shared`'s `tokens`.

use crate::characteristics::Types;
use crate::continuous::{Replacement, Rewrite};
use crate::effect::{Effect, KeywordEffect};
use crate::filter::Filter;
use crate::trigger::Trigger;

use crate::ability::Ability;

/// The largest N of devour: no printed card's is above 3.
pub const DEVOUR_MOST: u8 = 10;

const ENTRIES: usize = DEVOUR_MOST as usize + 1;

/// The creatures plain devour sacrifices.
static CREATURES: Filter = Filter::Types(Types::CREATURE);

/// Plain devour's replacements, by N (CR 702.82a).
pub(crate) static DEVOUR: [Replacement; ENTRIES] = {
    let mut replacements = [Replacement::NONE; ENTRIES];
    let mut n: u8 = 0;
    while n <= DEVOUR_MOST {
        replacements[n as usize] = Replacement::devour(n, &CREATURES);
        n += 1;
    }
    replacements
};

/// Exploit's effect (CR 702.110a).
pub(crate) static EXPLOIT: Effect = Effect::Keyword(&KeywordEffect::Exploit);

impl Ability {
    /// Devour N ([CR 702.82a]): "Devour is a static ability. “Devour N” means “As this object
    /// enters, you may sacrifice any number of creatures. This permanent enters with N +1/+1
    /// counters on it for each creature sacrificed this way.”"
    /// Mycoloth, Skullmulcher and Hellkite Hatchling have it. N runs from 0 to
    /// [`DEVOUR_MOST`]; a larger N fails to build.
    ///
    /// [CR 702.82a]: https://yawgatog.com/resources/magic-rules/#R70282a
    pub const fn devour(n: u8) -> Ability {
        assert!(n <= DEVOUR_MOST, "devour runs from 0 to 10");
        Ability::replacing(&DEVOUR[n as usize])
    }

    /// Devour [quality] N ([CR 702.82c]): "Devour [quality] is a variant of devour. “Devour
    /// [quality] N” means “As this object enters, you may sacrifice any number of [quality]
    /// permanents. This permanent enters with N +1/+1 counters on it for each permanent
    /// sacrificed this way.”" A `const fn` cannot make a static from its arguments, so the card
    /// keeps its [`Replacement::devour`] in a static of its own. Caprichrome has devour
    /// artifact 1 and Feasting Hobbit devour Food 3.
    ///
    /// [CR 702.82c]: https://yawgatog.com/resources/magic-rules/#R70282c
    pub const fn devour_filtered(replacement: &'static Replacement) -> Ability {
        assert!(
            matches!(replacement.rewrite, Rewrite::Devour { .. }),
            "devour_filtered takes a Replacement::devour"
        );
        Ability::replacing(replacement)
    }

    /// Exploit ([CR 702.110a]): "Exploit is a triggered ability. “Exploit” means “When this
    /// creature enters, you may sacrifice a creature.”" Sidisi, Undead Vizier and Silumgar
    /// Butcher have it; their "when [this] exploits a creature" abilities follow it.
    ///
    /// [CR 702.110a]: https://yawgatog.com/resources/magic-rules/#R702110a
    pub const fn exploit() -> Ability {
        Ability::triggered(&Trigger::ENTERS).effect(&EXPLOIT)
    }
}

/// The N and the filter of a devour replacement, if `replacement` is one.
pub(crate) const fn devour_of(replacement: &Replacement) -> Option<(u8, &'static Filter)> {
    if let Rewrite::Devour { per, filter } = replacement.rewrite {
        Some((per, filter))
    } else {
        None
    }
}
