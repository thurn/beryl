//! A permanent destroyed by a spell or ability that targets it is struck by a bolt first:
//! MTG Arena fires a bolt in the spell's colors from the stack to the target
//! (`TbrYIs2juCw 20:07.67`, Bitter Triumph: a flash on the spell, about 0.28 s of flight, and a
//! flash on the creature, which then breaks up). The step that shows the destruction is then of
//! the `destroyed by spell` case of `vanish` in `data/ui-conventions.json`: its time is the
//! bolt's flight and then the permanent's going, and it names two phases, `launch` and `hit`,
//! which the clients draw the bolt between.

use super::conventions::Conventions;
use super::effects::effects_in;
use super::{Phase, StepTiming};
use crate::protocol::{StackItem, TargetRef, Why, ZoneName};
use crate::script::{Act, Step, Subject, Table, Verb};

/// The case of a step that a bolt strikes first.
pub(super) const BOLTED: &str = "destroyed by spell";

/// Returns the resolving spell or ability if it targeted the permanent it destroyed.
/// Permanents destroyed by a sweep dissolve together in place
/// (Arena, `Ho50lkx10Zc 40:50.3`).
pub(super) fn bolt_from(step: &Step, found: &Table) -> Option<Subject> {
    let Act::Vanish {
        subject: Subject::Object { slot },
        from: ZoneName::Battlefield,
        why: Why::Destroy,
        ..
    } = step.act
    else {
        return None;
    };
    let cause = step.cause?;
    let target = TargetRef::Object { slot };
    let aimed = found.stack.iter().any(|entry| match (cause, &entry.item) {
        (
            Subject::Object { slot },
            StackItem::Spell {
                slot: spell,
                targets,
                ..
            },
        ) => slot == *spell && targets.contains(&target),
        (Subject::Ability { id }, StackItem::Ability { targets, .. }) => {
            entry.id == Some(id) && targets.contains(&target)
        }
        _ => false,
    });
    aimed.then_some(cause)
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

#[cfg(test)]
mod tests {
    #![allow(clippy::float_cmp)] // Timings here come directly from the conventions.

    use super::super::tests::{card, object, vanish};
    use super::super::time_script;
    use super::*;
    use crate::protocol::{ObjectId, Side};
    use crate::script::{Entry, Script};

    /// The timing of a permanent in slot 1 destroyed with `cause`. The stack holds a spell in
    /// slot 2 with the supplied targets.
    fn destroyed_by(cause: Option<Subject>, why: Why, targets: Vec<TargetRef>) -> StepTiming {
        let mut table = Table::empty(20);
        table
            .objects
            .insert(ObjectId(1), card(1, ZoneName::Battlefield, Side::OPPONENT));
        table
            .objects
            .insert(ObjectId(2), card(2, ZoneName::Stack, Side::YOU));
        table.stack.push(Entry {
            item: StackItem::Spell {
                slot: ObjectId(2),
                targets,
                x: 0,
                paid: Vec::new(),
                count: 1,
            },
            id: None,
        });
        let script = Script {
            reset: None,
            beats: vec![vec![Step {
                act: vanish(
                    object(1),
                    why,
                    Some(card(1, ZoneName::Graveyard, Side::OPPONENT)),
                ),
                cause,
            }]],
            timing: Vec::new(),
        };
        time_script(&script, &table).remove(0)
    }

    /// A permanent that a spell targets and destroys is struck by a bolt from the spell first
    /// (Arena, `TbrYIs2juCw 20:07.67`): its step lasts the bolt's flight and then the destroyed
    /// case's own time, names where the bolt leaves and lands, flashes the spell as the bolt leaves
    /// and the permanent, in the spell's colors, as it lands, and the permanent breaks up from then
    /// to the step's end.
    #[test]
    fn a_permanent_a_spell_destroys_is_struck_by_its_bolt_first() {
        let data = Conventions::get();
        let spell = object(2);
        let timing = destroyed_by(
            Some(spell),
            Why::Destroy,
            vec![TargetRef::Object { slot: ObjectId(1) }],
        );
        let destroyed = data.timing(Verb::Vanish, Some("destroyed"));
        assert_eq!(timing.case.as_deref(), Some("destroyed by spell"));
        let lands = data.lands();
        assert!(
            (timing.duration * (1.0 - lands) - destroyed.duration).abs() < 5.0,
            "the permanent goes for as long as a destroyed one: {} of {}",
            timing.duration * (1.0 - lands),
            destroyed.duration
        );
        let phases: Vec<_> = timing
            .phases
            .iter()
            .map(|phase| (phase.name.as_str(), phase.at))
            .collect();
        assert_eq!(phases, [("launch", 0.0), ("hit", lands)]);
        let effects: Vec<_> = timing
            .effects
            .iter()
            .map(|e| (e.name.as_str(), e.on, e.tint, e.into))
            .collect();
        assert_eq!(
            effects,
            [
                ("bolt-birth", Some(spell), None, None),
                ("bolt-hit", None, Some(spell), Some(lands)),
                ("dissolve", None, None, Some(lands)),
                ("death", None, None, Some(lands)),
            ]
        );
        let dissolve = &timing.effects[2];
        assert_eq!(
            dissolve.duration,
            Some(timing.duration * (1.0 - lands)),
            "the permanent breaks up until the step ends"
        );
    }

    /// A bolt starts only on the stack and only when a spell or ability destroys its target.
    #[test]
    fn a_destruction_bolt_requires_a_resolving_source_aimed_at_the_permanent() {
        for (cause, why, case) in [
            (None, Why::StateBased, "destroyed"),
            (None, Why::Destroy, "destroyed"),
            (Some(object(3)), Why::Destroy, "destroyed"),
            (Some(Subject::Ability { id: 7 }), Why::Destroy, "destroyed"),
            (Some(object(2)), Why::Sacrifice, "sacrificed"),
        ] {
            let timing = destroyed_by(cause, why, vec![TargetRef::Object { slot: ObjectId(1) }]);
            assert_eq!(timing.case.as_deref(), Some(case), "{cause:?} {why:?}");
            assert!(timing.phases.is_empty());
        }
    }

    /// A sweep dissolves each affected card in place, even when only one is destroyed.
    #[test]
    fn a_sweep_uses_the_in_place_dissolve() {
        let target_elsewhere = vec![TargetRef::Object { slot: ObjectId(3) }];
        for targets in [Vec::new(), target_elsewhere] {
            let timing = destroyed_by(Some(object(2)), Why::Destroy, targets);
            assert_eq!(timing.case.as_deref(), Some("destroyed"));
            assert!(timing.phases.is_empty());
            assert_eq!(timing.stagger, 0.0);
            assert!(
                timing
                    .effects
                    .iter()
                    .any(|effect| effect.name == "dissolve")
            );
        }
    }
}
