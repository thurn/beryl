//! Witnesses for the choices a creature makes as it enters or as its enters trigger resolves:
//! devour's and exploit's sacrifices, a creature entering after it for evolve, and the
//! creatures soulbond may pair it with.

use vellum_card::{KeywordEffect, Rewrite};
use vellum_engine::card::{Behavior, CardDef, Effect};
use vellum_scenario::Permanent;
use vellum_scenario_types::{ME, Resolve};

use super::Witness;
use crate::{names, props};

/// Devour and exploit with one creature of player 0's to sacrifice besides the card, so that
/// sacrificing it or not changes the counters or the exploit trigger (CR 702.82a, 702.110a).
const ONE_CREATURE: Witness = Witness {
    words: "with a creature to sacrifice",
    mine: &[Permanent::new(props::VANILLA.card)],
    theirs: &[],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// Devour and exploit with two creatures of player 0's, so that devour's count and per-creature
/// multiplier are told apart, and exploit's limit of one is seen.
const TWO_CREATURES: Witness = Witness {
    words: "with two creatures to sacrifice",
    mine: &[
        Permanent::new(props::VANILLA.card),
        Permanent::new(props::FLIER.card),
    ],
    theirs: &[],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// The witnesses of `def`'s entering sacrifices: a devour replacement or an exploit
/// instruction on any face. The starting positions already give the card no other creature
/// (none to sacrifice) and, for exploit, the card itself as the only choice.
pub(super) fn entry_witnesses(def: &CardDef) -> &'static [&'static Witness] {
    let sacrifices = (def.faces.iter())
        .flat_map(|face| face.abilities.iter().chain(face.grants))
        .any(|ability| {
            let devours = (ability.replacement())
                .is_some_and(|r| matches!(r.rewrite, Rewrite::Devour { .. }));
            let exploits = match ability.body() {
                Behavior::Data(effect) => {
                    effect.any(&|e| matches!(e, Effect::Keyword(KeywordEffect::Exploit)))
                }
                Behavior::Custom(_) => false,
            };
            devours || exploits
        });
    if sacrifices {
        &[&ONE_CREATURE, &TWO_CREATURES]
    } else {
        &[]
    }
}

/// Evolve (CR 702.100a): before the opening, player 0 casts Grizzled Outrider, a 5/5, which is
/// greater in power and toughness than an evolve creature already on the battlefield with the
/// counters its cost removes, so the evolve trigger is on the stack as the opening starts and
/// resolves in it. Where the card is still in hand, the 5/5 is only a creature it later
/// compares with.
const GREATER_CREATURE: Witness = Witness {
    words: "after a 5/5 creature entered",
    mine: &[Permanent::new(names::FOREST); 5],
    theirs: &[],
    hand: &[names::GRIZZLED_OUTRIDER],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[ME.casts(names::GRIZZLED_OUTRIDER), Resolve],
};

/// The witnesses of `def`'s evolve abilities ([`vellum_card::Ability::evolve`]).
pub(super) fn evolve_witnesses(def: &CardDef) -> &'static [&'static Witness] {
    let evolves = (def.faces.iter())
        .flat_map(|face| face.abilities.iter().chain(face.grants))
        .any(vellum_card::Ability::is_evolve);
    if evolves { &[&GREATER_CREATURE] } else { &[] }
}

/// The witnesses of `def`'s soulbond abilities ([`vellum_card::Ability::soulbond`]): one and
/// two other creatures of player 0's to pair with as it enters, so that pairing or not, and
/// with which, changes the creatures' power and toughness (CR 702.95a), and a creature
/// entering after it for its second ability. The starting positions give it none to pair with.
pub(super) fn soulbond_witnesses(def: &CardDef) -> &'static [&'static Witness] {
    let bonds = (def.faces.iter())
        .flat_map(|face| face.abilities.iter().chain(face.grants))
        .any(|ability| ability.is_soulbond() || ability.is_soulbond_other());
    if bonds {
        &[&ONE_CREATURE, &TWO_CREATURES, &GREATER_CREATURE]
    } else {
        &[]
    }
}
