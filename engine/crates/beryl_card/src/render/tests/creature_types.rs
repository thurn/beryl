use crate::continuous::{LayerSpec, Modification};
use crate::effect::build::{modify, target};
use crate::phrases::creature_you_control;
use crate::prelude::{Ability, Cost, Duration, Effect, Objects};
use crate::render::render_ability;
use crate::target::{TargetKind, TargetSpec};
use crate::{Filter, Types, Zone};

/// Amoeboid Changeling's "{T}: Target creature gains all creature types until end of turn."
#[test]
fn gaining_all_creature_types_renders_as_its_oracle_sentence() {
    static GAINS: Effect = modify(
        target(),
        &[Modification::AddEveryCreatureType],
        Duration::EndOfTurn,
    );
    static CREATURE: [TargetSpec; 1] = [TargetSpec::one(
        TargetKind::Permanent,
        Filter::Types(Types::CREATURE),
    )];
    assert_eq!(
        render_ability(
            &Ability::activated(Cost::TAP)
                .targeting(&CREATURE)
                .effect(&GAINS)
        ),
        "{T}: Target creature gains all creature types until end of turn."
    );
}

/// The first sentence of Maskwood Nexus: "Creatures you control are every creature type."
#[test]
fn being_every_creature_type_renders_as_its_oracle_sentence() {
    static EVERY: LayerSpec = LayerSpec {
        affected: Objects::All {
            zone: Zone::Battlefield,
            filter: creature_you_control(),
        },
        condition: None,
        modifications: &[Modification::AddEveryCreatureType],
    };
    assert_eq!(
        render_ability(&Ability::static_ability(&EVERY)),
        "Creatures you control are every creature type."
    );
}
