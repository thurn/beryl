use super::*;
use crate::ability::Ability;
use crate::characteristics::Types;
use crate::effect::Comparison;
use crate::ids::Zone;
use crate::target::{TargetKind, TargetSpec};
use crate::trigger::Trigger;

/// "Whenever an opponent casts a noncreature spell, if you control an artifact, destroy
/// target tapped land": a filter in each place an ability holds one, some nested.
static ABILITY: Ability = Ability::triggered(&Trigger::casts(
    Players::EachOpponent,
    Filter::Not(&Filter::Types(Types::CREATURE)),
))
.effect(&crate::effect::build::destroy(Objects::All {
    zone: Zone::Battlefield,
    filter: Filter::ManaValueAtMost(2),
}))
.targeting(&[TargetSpec::one(
    TargetKind::Permanent,
    Filter::All(&[Filter::Tapped, Filter::Types(Types::LAND)]),
)])
.only_if(&Condition::Compare(
    Amount::Count(&Objects::All {
        zone: Zone::Battlefield,
        filter: Filter::Whose(&Players::You),
    }),
    Comparison::AtLeast,
    Amount::Fixed(1),
));

#[test]
fn a_walk_meets_every_filter_of_an_ability_and_those_inside_them() {
    let mut met = Vec::new();
    ABILITY.filters(&mut |filter| met.push(format!("{filter:?}")));
    let outer = |debug: &str| debug.split('(').next().unwrap().to_owned();
    assert_eq!(
        met.iter().map(|debug| outer(debug)).collect::<Vec<_>>(),
        [
            "All",
            "Tapped",
            "Types",
            "Not",
            "Types",
            "Whose",
            "ManaValueAtMost"
        ]
    );
}
