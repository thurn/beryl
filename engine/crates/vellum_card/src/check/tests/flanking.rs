//! Flanking's bit and its ability go together on a face and in a grant.

use crate::ability::Ability;
use crate::characteristics::Keywords;
use crate::check::Malformed;
use crate::continuous::{Duration, LayerSpec, Modification};
use crate::definition::{CardDef, Face, Shape};
use crate::effect::{Effect, Objects};
use crate::index::SpecIx;
use crate::target::{TargetKind, TargetSpec};

fn check(face: Face) -> Result<(), Malformed> {
    let face: &'static Face = Box::leak(Box::new(face));
    CardDef {
        name: "Test",
        shape: Shape::Single,
        faces: std::slice::from_ref(face),
        tokens: &[],
    }
    .check()
}

const FLANKING: &[Ability] = &[Ability::flanking()];

#[test]
fn a_face_with_flanking_has_the_bit_and_the_ability() {
    let both = Face::EMPTY.keywords(Keywords::FLANKING).abilities(FLANKING);
    assert_eq!(check(both), Ok(()));
    assert_eq!(
        check(Face::EMPTY.keywords(Keywords::FLANKING)),
        Err(Malformed::Flanking),
        "the bit with no ability"
    );
    assert_eq!(
        check(Face::EMPTY.abilities(FLANKING)),
        Err(Malformed::Flanking),
        "the ability with no bit"
    );
    assert_eq!(
        check(Face::EMPTY.abilities(&const { [Ability::bushido(1)] })),
        Ok(()),
        "bushido is not flanking"
    );
}

const TARGET: [TargetSpec; 1] = [TargetSpec::one(
    TargetKind::Permanent,
    crate::filter::Filter::Any,
)];

/// "Target creature gains flanking until end of turn", as Jabari's Banner says it, with
/// `modifications`.
fn gains(modifications: &'static [Modification]) -> Ability {
    Ability::activated(crate::cost::Cost::TAP)
        .targeting(&TARGET)
        .effect(Box::leak(Box::new(Effect::Modify {
            objects: Objects::Target(SpecIx::new(0)),
            modifications,
            duration: Duration::EndOfTurn,
        })))
}

#[test]
fn a_grant_of_flanking_gives_the_bit_and_the_ability() {
    const BOTH: &[Modification] = &[
        Modification::AddKeywords(Keywords::FLANKING),
        Modification::grant(0),
    ];
    const BIT: &[Modification] = &[Modification::AddKeywords(Keywords::FLANKING)];
    const ABILITY: &[Modification] = &[Modification::grant(0)];
    let face = |modifications| {
        let abilities: &'static [Ability] = Box::leak(Box::new([gains(modifications)]));
        Face::EMPTY.abilities(abilities).grants(FLANKING)
    };
    assert_eq!(check(face(BOTH)), Ok(()));
    assert_eq!(check(face(BIT)), Err(Malformed::FlankingGrant));
    assert_eq!(check(face(ABILITY)), Err(Malformed::FlankingGrant));

    // An equipment's "Equipped creature has flanking" says the same in a static ability.
    let equipment = |modifications| {
        let abilities: &'static [Ability] = Box::leak(Box::new([Ability::static_ability(
            Box::leak(Box::new(LayerSpec {
                affected: Objects::AttachedTo,
                condition: None,
                modifications,
            })),
        )]));
        Face::EMPTY.abilities(abilities).grants(FLANKING)
    };
    assert_eq!(check(equipment(BOTH)), Ok(()));
    assert_eq!(check(equipment(BIT)), Err(Malformed::FlankingGrant));
}
