//! Flanking and bushido N: as a face's keyword line, as a granted keyword and alone on a stack
//! plate.

use crate::continuous::{Duration, Modification};
use crate::definition::{CardDef, Face, card};
use crate::effect::{Effect, Objects};
use crate::index::SpecIx;
use crate::render::{render, render_ability};
use crate::target::{TargetKind, TargetSpec};
use crate::{Ability, Cost, Filter, Keywords, Types};

static CAVALRY: CardDef = card(
    "Test Cavalry",
    &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        keywords: Keywords::FLANKING,
        abilities: &[Ability::flanking()],
        ..Face::EMPTY
    }],
);

static SAMURAI: CardDef = card(
    "Test Samurai",
    &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[Ability::bushido(2), Ability::bushido(1)],
        ..Face::EMPTY
    }],
);

static TARGET: [TargetSpec; 1] = [TargetSpec::one(TargetKind::Permanent, Filter::Any)];
static GAINS: Effect = Effect::Modify {
    objects: Objects::Target(SpecIx::new(0)),
    modifications: &[
        Modification::AddKeywords(Keywords::FLANKING),
        Modification::grant(0),
    ],
    duration: Duration::EndOfTurn,
};
static BANNER: CardDef = card(
    "Test Banner",
    &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::activated(Cost::TAP)
            .targeting(&TARGET)
            .effect(&GAINS)],
        grants: &[Ability::flanking()],
        ..Face::EMPTY
    }],
);

#[test]
fn flanking_is_its_keyword_once() {
    assert_eq!(render(&CAVALRY), "Flanking");
    assert_eq!(
        render_ability(&Ability::flanking()),
        "Flanking (Whenever a creature without flanking blocks this creature, the blocking creature gets -1/-1 until end of turn.)"
    );
    assert!(
        render(&BANNER).ends_with("gains flanking until end of turn."),
        "{}",
        render(&BANNER)
    );
}

#[test]
fn bushido_is_its_keyword_and_number() {
    assert_eq!(
        render(&SAMURAI),
        "Bushido 2 (Whenever this creature blocks or becomes blocked, it gets +2/+2 until end of turn.)\n\
         Bushido 1 (Whenever this creature blocks or becomes blocked, it gets +1/+1 until end of turn.)"
    );
    assert_eq!(Ability::bushido(3).bushido_n(), Some(3));
    assert_eq!(Ability::flanking().bushido_n(), None);
    assert!(!Ability::bushido(1).is_flanking());
    assert!(Ability::flanking().is_flanking());
}
