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

#[test]
fn toughness_threshold_and_shared_power_threshold_render_as_oracle_text() {
    use crate::effect::build::{exile, target};
    use crate::{Ability, Filter, TargetSpec};

    const TOUGHNESS: Filter = Filter::ToughnessAtMost(1);
    const EITHER: Filter = Filter::AnyOf(&[Filter::PowerAtMost(1), TOUGHNESS]);
    const EFFECT: crate::Effect = exile(target());
    const TOUGHNESS_TARGET: TargetSpec = TargetSpec::permanent(Filter::All(&[
        Filter::Types(crate::Types::CREATURE),
        TOUGHNESS,
    ]));
    const EITHER_TARGET: TargetSpec = TargetSpec::permanent(Filter::All(&[
        Filter::Types(crate::Types::CREATURE),
        EITHER,
    ]));

    assert_eq!(
        super::render_ability(&Ability::spell().target(&TOUGHNESS_TARGET).effect(&EFFECT)),
        "Exile target creature with toughness 1 or less."
    );
    assert_eq!(
        super::render_ability(&Ability::spell().target(&EITHER_TARGET).effect(&EFFECT)),
        "Exile target creature with power or toughness 1 or less."
    );
}

#[test]
fn targeting_trigger_names_the_opponent_who_controls_the_spell() {
    use crate::effect::build::{draw, you};
    use crate::{Ability, Players, Trigger};

    const EFFECT: crate::Effect = draw(you(), 1);
    const TRIGGER: Trigger = Trigger::BECOMES_TARGET_OF_SPELL.whose(Players::EachOpponent);
    assert_eq!(
        super::render_ability(&Ability::triggered(&TRIGGER).effect(&EFFECT)),
        "Whenever this permanent becomes the target of a spell an opponent controls, draw a card."
    );
}
