//! The capabilities a game's table finds: what its cards say, and no capability that no card
//! of the game can need, including those numbered past the first word of the set.

use vellum_card::effect::build::modify;
use vellum_card::{Ability, CardDef, Cost, Duration, Face, Keywords, Modification, Objects, Types};

use super::LAND;
use super::cast::{Game, REMOVAL};
use crate::facade::table::Capability;
use crate::facade::{CardTable, Profile};

/// A creature with deathtouch that can give itself shroud.
static GUARD: CardDef = CardDef {
    name: "Test Guard",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        keywords: Keywords::DEATHTOUCH,
        abilities: &[Ability::activated(Cost::NONE).effect(&modify(
            Objects::This,
            &[Modification::AddKeywords(Keywords::SHROUD)],
            Duration::EndOfTurn,
        ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &REMOVAL, &GUARD]);

/// The capabilities declared for mechanics that no card sets yet. A game of ordinary cards
/// has none of them, so their code costs it nothing.
const UNSET: [Capability; 34] = [
    Capability::OpeningHand,
    Capability::DrawnMemo,
    Capability::Miracle,
    Capability::HandMana,
    Capability::Phyrexian,
    Capability::ColorsSpent,
    Capability::Ninjutsu,
    Capability::Stun,
    Capability::Hexproof,
    Capability::LifeLost,
    Capability::ClassProtection,
    Capability::PlayerMarks,
    Capability::Dungeons,
    Capability::AlternativeCostRule,
    Capability::SelfCostReduction,
    Capability::EmblemStatics,
    Capability::ManaValueAmount,
    Capability::SpellsCastThisGame,
    Capability::NoncreatureSpellsCast,
    Capability::LeftBattlefield,
    Capability::AbilityUsedThisTurn,
    Capability::BatchedZoneTriggers,
    Capability::ManaSpent,
    Capability::ManaSpentOnAnySpell,
    Capability::Replicate,
    Capability::AbilityCostReduction,
    Capability::CantSpendMana,
    Capability::Shadow,
    Capability::SpellColorsCast,
    Capability::OffBattlefieldSelfStatic,
    Capability::CostedModes,
    Capability::DynamicCastLimit,
    Capability::Ascend,
    Capability::LifeGained,
];

#[test]
fn a_game_has_its_cards_capabilities_in_both_words_and_no_others() {
    let g = Game::with(
        &CARDS,
        &[(18, LAND.name), (1, REMOVAL.name), (1, GUARD.name)],
        Profile::EXACT,
    );
    assert!(g.t.can(Capability::Deathtouch));
    assert!(g.t.can(Capability::Shroud));
    assert!(g.t.can_either(Capability::Shroud, Capability::EmblemStatics));
    for capability in UNSET {
        assert!(!g.t.can(capability), "{capability:?}");
    }
    assert!(!g.t.can_any(UNSET));
    // At least one of them is in the second word of the set.
    assert!(UNSET.iter().any(|&c| c as u32 >= u64::BITS));
}
