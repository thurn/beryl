//! The three ways a spell or ability's targets change ([`TargetChange`]), and the target
//! "spell or ability" with and without "with a single target", against their Oracle text.

use crate::effect::build::target;
use crate::prelude::{Ability, Cost, Effect, Objects, StackEffect, TargetChange, TargetSpec};
use crate::render::render_ability;

const fn change(how: TargetChange) -> Effect {
    Effect::OnStack(StackEffect::ChangeTargets { of: target(), how })
}

#[test]
fn change_the_target_renders_with_a_single_target() {
    static CHANGE: Effect = change(TargetChange::ChangeTheTarget);
    assert_eq!(
        render_ability(
            &Ability::spell()
                .target(&const { TargetSpec::spell().with_a_single_target() })
                .effect(&CHANGE)
        ),
        "Change the target of target spell with a single target."
    );
    assert_eq!(
        render_ability(
            &Ability::spell()
                .target(&const { TargetSpec::spell_or_ability().with_a_single_target() })
                .effect(&CHANGE)
        ),
        "Change the target of target spell or ability with a single target."
    );
}

#[test]
fn choose_new_targets_renders_as_a_choice() {
    static CHOOSE: Effect = change(TargetChange::ChooseNew);
    assert_eq!(
        render_ability(
            &Ability::spell()
                .target(&const { TargetSpec::spell() })
                .effect(&CHOOSE)
        ),
        "You may choose new targets for target spell."
    );
}

#[test]
fn change_one_to_renders_its_new_target() {
    static TO_THIS: Effect = change(TargetChange::ChangeOneTo(Objects::This));
    assert_eq!(
        render_ability(
            &Ability::activated(Cost::NONE)
                .target(&const { TargetSpec::spell_or_ability() })
                .effect(&TO_THIS)
        ),
        "{0}: Change the target of target spell or ability to this permanent."
    );
}
