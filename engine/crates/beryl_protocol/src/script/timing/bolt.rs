//! A permanent that a resolving spell or ability destroys is struck by a bolt from it first:
//! MTG Arena fires a bolt in the spell's colors from the stack to what it destroys
//! (`TbrYIs2juCw 20:07.67`, Bitter Triumph: a flash on the spell, about 0.28 s of flight, and a
//! flash on the creature, which then breaks up). The step that shows the destruction is then of
//! the `destroyed by spell` case of `vanish` in `data/ui-conventions.json`: its time is the
//! bolt's flight and then the permanent's going, and it names two phases, `launch` and `hit`,
//! which the clients draw the bolt between.

use super::conventions::Conventions;
use super::effects::effects_in;
use super::{Phase, StepTiming};
use crate::protocol::{StackItem, Why, ZoneName};
use crate::script::{Act, Step, Subject, Table, Verb};

/// The case of a step that a bolt strikes first.
pub(super) const BOLTED: &str = "destroyed by spell";

/// What the bolt that strikes the permanent `step` destroys leaves from: the spell or ability on
/// the stack, as `found` has it, that the step's cause names. None for a permanent that is not
/// destroyed, or that the rules of the game destroy (a creature with lethal damage, which a
/// state-based action puts in its graveyard) or that something off the stack destroys.
pub(super) fn bolt_from(step: &Step, found: &Table) -> Option<Subject> {
    let Act::Vanish {
        subject: Subject::Object { .. },
        from: ZoneName::Battlefield,
        why: Why::Destroy,
        ..
    } = step.act
    else {
        return None;
    };
    let cause = step.cause?;
    let on_stack = found.stack.iter().any(|entry| match (cause, &entry.item) {
        (Subject::Object { slot }, StackItem::Spell { slot: spell, .. }) => slot == *spell,
        (Subject::Ability { id }, StackItem::Ability { .. }) => entry.id == Some(id),
        _ => false,
    });
    on_stack.then_some(cause)
}

/// `timing`, the step `act`'s as its act alone gives it, as a bolt from `from` strikes it first:
/// the `destroyed by spell` case's time, its phases, and its own effects, which may be on the
/// bolt's source or take their colors from it.
pub(super) fn bolted(act: &Act, from: Subject, timing: StepTiming) -> StepTiming {
    let data = Conventions::get();
    let own = data.timing(Verb::Vanish, Some(BOLTED));
    let lands = data.lands();
    StepTiming {
        case: Some(BOLTED.to_owned()),
        phases: vec![
            Phase {
                name: "launch".to_owned(),
                at: 0.0,
            },
            Phase {
                name: "hit".to_owned(),
                at: lands,
            },
        ],
        effects: effects_in(act, Some(BOLTED), Some(from), own.duration, None),
        duration: own.duration,
        delay: own.delay,
        curve: own.curve,
        ..timing
    }
}
