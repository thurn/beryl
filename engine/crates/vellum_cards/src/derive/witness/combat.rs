//! Witnesses for creatures meeting each other: the creatures a fight takes, the blockers that
//! flanking, the evasion keywords, and infect and wither tell apart, and the second attacker
//! that "attacks alone" needs.

use vellum_card::{Keywords, Modification};
use vellum_engine::card::{Ability, CardDef, TriggerEvent};
use vellum_scenario::Permanent;

use super::Witness;
use crate::names;

/// `Effect::Fight`: player 0 gets Balduvian Bears and player 1 Wind Drake, a 2/2 flier (so a
/// filter of fliers has a target), and Craw Wurm, a 6/4, so that which creature fights which
/// changes who dies.
pub(super) const FIGHT_PAIR: Witness = Witness {
    words: "with creatures to fight",
    mine: &[Permanent::new(names::BALDUVIAN_BEARS)],
    theirs: &[
        Permanent::new(names::WIND_DRAKE),
        Permanent::new(names::CRAW_WURM),
    ],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// Flanking's "a creature without flanking" (CR 702.25a): player 1 gets an untapped Benalish
/// Cavalry, which has flanking, beside Balduvian Bears, which has none, so that a flanking
/// attacker meets a blocker its trigger ignores as well as one it shrinks. A mutant that drops
/// the filter shrinks the Cavalry too.
const FLANKING_BLOCKER: Witness = Witness {
    words: "with a blocker with flanking",
    mine: &[],
    theirs: &[
        Permanent::new(names::BENALISH_CAVALRY),
        Permanent::new(names::BALDUVIAN_BEARS),
    ],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// "Attacks alone" (CR 506.5), exalted's trigger: player 0 gets Balduvian Bears, under its
/// control since the turn began, so the openings attack with one creature, which attacks
/// alone, and with two, which triggers nothing. A mutant that triggers on any attack differs
/// on the second.
const SECOND_ATTACKER: Witness = Witness {
    words: "with a second attacker",
    mine: &[Permanent::new(names::BALDUVIAN_BEARS)],
    theirs: &[],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// Fear, intimidate, skulk and horsemanship (CR 702.36b, CR 702.13b, CR 702.118b,
/// CR 702.31b): player 1 gets untapped blockers of each kind, Balduvian Bears (a green 2/2),
/// Ornithopter (an artifact creature), Dross Prowler (a black 2/1), Shu Cavalry (with
/// horsemanship) and Craw Wurm (a 6/4). Each is a legal blocker under some of the keywords
/// and not under others, so a mutant that swaps one keyword for another changes which blocks
/// are offered.
const EVASION_BLOCKERS: Witness = Witness {
    words: "with blockers of each kind",
    mine: &[],
    theirs: &[
        Permanent::new(names::BALDUVIAN_BEARS),
        Permanent::new(names::ORNITHOPTER),
        Permanent::new(names::DROSS_PROWLER),
        Permanent::new(names::SHU_CAVALRY),
        Permanent::new(names::CRAW_WURM),
    ],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// Infect and wither (CR 702.90c, CR 702.80a): player 1 gets untapped blockers, Balduvian
/// Bears with a +1/+1 counter, which a -1/-1 counter cancels (CR 704.5q), and Craw Wurm (a
/// 6/4), which survives the counters of a small attacker and shows how many it got. A mutant
/// that marks damage instead leaves no counters, and one that forgets the pairs leaves both
/// kinds on the Bears.
const DAMAGE_COUNTER_BLOCKERS: Witness = Witness {
    words: "with blockers for -1/-1 counters",
    mine: &[],
    theirs: &[
        Permanent::new(names::BALDUVIAN_BEARS).counters(vellum_card::CounterKind::PlusOne, 1),
        Permanent::new(names::CRAW_WURM),
    ],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// The keywords [`EVASION_BLOCKERS`] tells apart.
const BLOCKING_RESTRICTIONS: Keywords = Keywords::FEAR
    .union(Keywords::INTIMIDATE)
    .union(Keywords::SKULK)
    .union(Keywords::HORSEMANSHIP);

/// Whether a face of `def` has, or a static ability of it grants, one of `keywords`.
fn has_any(def: &CardDef, keywords: Keywords) -> bool {
    def.faces.iter().any(|face| {
        face.keywords.intersects(keywords)
            || (face.abilities.iter().chain(face.grants))
                .filter_map(Ability::layer)
                .flat_map(|layer| layer.modifications)
                .any(|m| matches!(m, Modification::AddKeywords(k) if k.intersects(keywords)))
    })
}

/// The combat witnesses `def` needs, each once.
pub(super) fn combat_witnesses(def: &CardDef) -> Vec<&'static Witness> {
    let mut abilities = def
        .faces
        .iter()
        .flat_map(|face| face.abilities.iter().chain(face.grants));
    let mut found = Vec::new();
    if abilities.clone().any(Ability::is_flanking) {
        found.push(&FLANKING_BLOCKER);
    }
    if abilities.any(|ability| {
        ability
            .trigger()
            .is_some_and(|trigger| trigger.event == TriggerEvent::AttacksAlone)
    }) {
        found.push(&SECOND_ATTACKER);
    }
    if has_any(def, BLOCKING_RESTRICTIONS) {
        found.push(&EVASION_BLOCKERS);
    }
    if has_any(def, Keywords::DAMAGE_AS_COUNTERS) {
        found.push(&DAMAGE_COUNTER_BLOCKERS);
    }
    found
}
