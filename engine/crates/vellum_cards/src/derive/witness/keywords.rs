//! Witnesses of the instructions that keywords define ([`KeywordEffect`]).

use vellum_scenario::Permanent;
use vellum_scenario_types::{ME, Resolve};

use super::Witness;
use crate::{names, props};

/// `KeywordEffect::Bolster`: two creatures of player 0's tied for the least toughness, a 3/1
/// and a 2/1, so that the player chooses which gets the counters (CR 701.39a).
pub(super) const TIED_CREATURES: Witness = Witness {
    words: "with two creatures tied for the least toughness",
    mine: &[
        Permanent::new(props::FLIER.card),
        Permanent::new(props::VANILLA.card),
    ],
    theirs: &[],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// `KeywordEffect::Bolster`: a 2/1 that Holy Strength makes a 3/3 beside a 2/2, so that
/// bolster reading printed toughness would choose the 2/1 and reading toughness as continuous
/// effects leave it chooses the 2/2.
pub(super) const CHANGED_TOUGHNESS: Witness = Witness {
    words: "with a creature whose toughness an Aura raised",
    mine: &[
        Permanent::new(names::PLAINS),
        Permanent::new(props::VANILLA.card),
        Permanent::new(props::GREEN_CREATURE.card),
    ],
    theirs: &[],
    hand: &[names::HOLY_STRENGTH],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[
        ME.casts(names::HOLY_STRENGTH),
        ME.targets(props::VANILLA.card),
        Resolve,
    ],
};

/// The Elemental token Young Pyromancer creates, and the Eldrazi Spawn token Nest Invader
/// creates: creature tokens whose definitions a game has when those cards are in it.
const ELEMENTAL: &str = cards_2013::m14::young_pyromancer::ELEMENTAL.name;
const SPAWN: &str = crate::tokens::ELDRAZI_SPAWN.name;

/// `KeywordEffect::Populate`: one creature token, which populate copies without asking. The
/// card that creates it is in hand so that the game has its definition.
pub(super) const ONE_CREATURE_TOKEN: Witness = Witness {
    words: "with a creature token",
    mine: &[Permanent::token(ELEMENTAL)],
    theirs: &[],
    hand: &[names::YOUNG_PYROMANCER],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// `KeywordEffect::Populate`: two different creature tokens, so that the player chooses which
/// to copy (CR 701.36a), and one of the opponent's, which populate never copies.
pub(super) const TWO_CREATURE_TOKENS: Witness = Witness {
    words: "with two different creature tokens",
    mine: &[Permanent::token(ELEMENTAL), Permanent::token(SPAWN)],
    theirs: &[Permanent::token(ELEMENTAL)],
    hand: &[names::YOUNG_PYROMANCER, names::NEST_INVADER],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// `KeywordEffect::CreateAttached`: a creature that already has player 0's Monster Role, so a
/// new Role of player 0's on it puts the old one into the graveyard (CR 704.5z).
pub(super) const ROLE_ON_CREATURE: Witness = Witness {
    words: "with a creature that has a Role",
    mine: &[
        Permanent::new(names::MOUNTAIN),
        Permanent::new(props::VANILLA.card),
    ],
    theirs: &[],
    hand: &[names::MONSTROUS_RAGE],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[ME.casts(names::MONSTROUS_RAGE), Resolve],
};

/// `KeywordEffect::Incubate`: two untapped lands, enough to transform the Incubator.
pub(super) const MANA_TO_TRANSFORM: Witness = Witness {
    words: "with mana to transform an Incubator",
    mine: &[Permanent::new(names::PLAINS), Permanent::new(names::PLAINS)],
    theirs: &[],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};
