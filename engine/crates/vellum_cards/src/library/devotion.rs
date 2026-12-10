//! Devotion ([CR 700.5](https://yawgatog.com/resources/magic-rules/#R7005)) in a static
//! ability's condition: a Theros God.

use vellum_engine::TurnStep;
use vellum_scenario::{P0, Scenario};

use vellum_scenario_types::{ME, Resolve, THEM, advance_to};

use crate::names;

const PURPHOROS: &str = names::PURPHOROS_GOD_OF_THE_FORGE;
const RECKONER: &str = names::BOROS_RECKONER;
const SWIFTSPEAR: &str = names::MONASTERY_SWIFTSPEAR;

/// "As long as your devotion to red is less than five, Purphoros isn't a creature." Devotion
/// counts the red symbols in the mana costs of the permanents you control ([CR 700.5]): "A
/// player's devotion to [color] is equal to the number of mana symbols of that color among the
/// mana costs of permanents that player controls." A hybrid symbol of red counts too. With Purphoros's {R} and Boros Reckoner's three
/// {R/W}, devotion is 4 and Purphoros isn't a creature, but its triggered ability still works.
/// Monastery Swiftspear's {R} makes 5, and Purphoros, on the battlefield since the turn began,
/// attacks.
///
/// [CR 700.5]: https://yawgatog.com/resources/magic-rules/#R7005
pub const BELOW_DEVOTION: &[Scenario] = &[Scenario::new(
    "Purphoros at devotion 4 is no creature, and a fifth red symbol makes it attack",
)
.interaction(&[RECKONER, SWIFTSPEAR])
.battlefield(P0, &[PURPHOROS, RECKONER, names::MOUNTAIN])
.hand(P0, &[SWIFTSPEAR])
.actions(&[
    advance_to(1, TurnStep::PrecombatMain),
    ME.creature(PURPHOROS, false),
    ME.casts(SWIFTSPEAR),
    Resolve,
    Resolve,
    THEM.life(18),
    ME.creature(PURPHOROS, true),
    advance_to(1, TurnStep::BeginningOfCombat),
    ME.passes(),
    ME.attacks_with(PURPHOROS),
    ME.done_attacking(),
    advance_to(1, TurnStep::PostcombatMain),
    THEM.life(12),
])];
