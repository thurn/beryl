//! Witnesses for life gain and devotion: a lifelink attacker that two creatures can block, for
//! "whenever you gain life", and red devotion of four and five, for a God's "as long as your
//! devotion to red is less than five".

use vellum_card::{Amount, Colors, Comparison, Condition, Players};
use vellum_engine::card::{Ability, CardDef, TriggerEvent};
use vellum_scenario::Permanent;
use vellum_scenario_types::{ME, Resolve};

use super::Witness;
use crate::{names, props};

/// "Whenever you gain life" (CR 119.9), and each lifelink source one life gain event
/// (CR 702.15e): player 0 gets Gifted Aetherborn, a 2/3 with deathtouch and lifelink, under its
/// control since the turn began, and player 1 Grizzly Bears and a vanilla creature, which can
/// both block it and be dealt 1 lethal damage each. A mutant that triggers on another event,
/// or for another player, differs once it deals damage, and one that counted each recipient
/// differs when both block.
const LIFELINKER_AND_BLOCKERS: Witness = Witness {
    words: "with a lifelinker and two blockers",
    mine: &[Permanent::new(names::GIFTED_AETHERBORN)],
    theirs: &[
        Permanent::new(names::GRIZZLY_BEARS),
        Permanent::new(props::VANILLA.card),
    ],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// Red devotion of four with a God's own {R}: Hearthfire Hobgoblin's three {R/W} hybrid
/// symbols, which also count toward white (CR 700.5). A mutant that compares with four instead
/// of five differs here.
const RED_DEVOTION_FOUR: Witness = Witness {
    words: "with three red hybrid symbols",
    mine: &[Permanent::new(names::HEARTHFIRE_HOBGOBLIN)],
    theirs: &[],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// Red devotion of five with a God's own {R}: Hearthfire Hobgoblin's three hybrid symbols and
/// the {R} of Mons's Goblin Raiders, cast first. A mutant that compares with six, or counts
/// white, differs here.
const RED_DEVOTION_FIVE: Witness = Witness {
    words: "with four red symbols",
    mine: &[
        Permanent::new(names::HEARTHFIRE_HOBGOBLIN),
        Permanent::new(names::MOUNTAIN),
    ],
    theirs: &[],
    hand: &[names::MONSS_GOBLIN_RAIDERS],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[ME.casts(names::MONSS_GOBLIN_RAIDERS), Resolve],
};

/// Whether a static ability of `def` is "as long as your devotion to [colors]" with red among
/// the colors.
fn compares_red_devotion(def: &CardDef) -> bool {
    def.faces
        .iter()
        .flat_map(|face| face.abilities)
        .filter_map(Ability::layer)
        .any(|layer| {
            matches!(
                layer.condition,
                Some(Condition::Compare(
                    Amount::Devotion {
                        players: Players::You,
                        colors,
                    },
                    Comparison::LessThan,
                    _,
                )) if colors.intersects(Colors::RED)
            )
        })
}

/// The life gain and devotion witnesses `def` needs, each once.
pub(super) fn devotion_witnesses(def: &CardDef) -> Vec<&'static Witness> {
    let mut found = Vec::new();
    let gains_life = def
        .faces
        .iter()
        .flat_map(|face| face.abilities)
        .filter_map(Ability::trigger)
        .any(|trigger| trigger.event == TriggerEvent::GainsLife);
    if gains_life {
        found.push(&LIFELINKER_AND_BLOCKERS);
    }
    if compares_red_devotion(def) {
        found.push(&RED_DEVOTION_FOUR);
        found.push(&RED_DEVOTION_FIVE);
    }
    found
}
