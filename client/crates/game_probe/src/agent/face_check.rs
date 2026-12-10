//! Generic replay check for face and row preservation during playback: a battlefield permanent
//! whose face changes during a script (via exile-and-return or an in-place flip) keeps its prior
//! face and battlefield row until the changing step takes effect, and shows its new face and row
//! only from that step onward.

use game_play::play::record::{MoveKey, ScriptRecord, StepRecord};
use game_table::table::{Group, Place};
use kit_frame::frame::{Frame, Place as FramePlace};
use kit_probe::agent::tree::locator_of;
use kit_probe::agent::{Fault, Rule, Subject};
use kit_scene::hit::bounds;
use vellum_protocol::GameUpdate;
use vellum_protocol::protocol::{ObjectView, ZoneName};
use vellum_protocol::script::{Script, Verb};

use super::steps::card_of;

/// One face-changing transition observed in a script's history.
pub struct FaceCheck {
    slot: usize,
    script_start: u64,
    /// Exclusive upper bound during which the card must keep `front_name` and `front_place`.
    before_until: u64,
    /// Inclusive lower bound from which the card must show `back_name` and `back_place`.
    after_from: u64,
    /// Inclusive upper bound until which the card must keep `back_name` and `back_place`.
    after_until: u64,
    front_name: String,
    front_place: FramePlace,
    back_name: String,
    back_place: FramePlace,
    step_desc: String,
}

fn battlefield_place(object: &ObjectView) -> Option<FramePlace> {
    if object.zone != ZoneName::Battlefield || object.attached_to.is_some() {
        return None;
    }
    let Group::Row { side, row } = Group::of_in(object, false)? else {
        return None;
    };
    Some(
        Place::Card {
            zone: ZoneName::Battlefield,
            side,
            row: Some(row),
        }
        .into(),
    )
}

/// Finds every battlefield face-change transition across `history` using the recorded views.
#[must_use]
pub fn collect(views: &[GameUpdate], history: &[ScriptRecord]) -> Vec<FaceCheck> {
    let mut checks = Vec::new();
    for script in history {
        let (Some(script_start), Some(script_end)) = (script.start, script.real(script.end)) else {
            continue;
        };
        let Some(view_num) = script.steps.first().map(|step| step.view) else {
            continue;
        };
        let (Some(before), Some(after)) = (
            view_num.checked_sub(2).and_then(|i| views.get(i)),
            view_num.checked_sub(1).and_then(|i| views.get(i)),
        ) else {
            continue;
        };
        let Some(after_script) = after.view.script.as_ref().filter(|s| s.reset.is_none()) else {
            continue;
        };
        let span = (script_start, script_end);
        for (i, step) in script.steps.iter().enumerate() {
            if let Some(check) =
                step_face_check(script, after_script, &before.view.objects, span, i, step)
            {
                checks.push(check);
            }
        }
    }
    checks
}

fn step_face_check(
    script: &ScriptRecord,
    after_script: &Script,
    before_objects: &[ObjectView],
    span: (u64, u64),
    i: usize,
    step: &StepRecord,
) -> Option<FaceCheck> {
    let slot = step.subject?;
    let before_obj = before_objects
        .iter()
        .find(|object| usize::from(object.slot.0) == slot)?;
    let front_name = before_obj.name.as_deref()?;
    let front_place = battlefield_place(before_obj)?;
    // Only check the first face-changing transition on this slot in this script so
    // `before_obj` is guaranteed to be the card's state before the transition.
    if script.steps[..i].iter().any(|prev| {
        prev.subject == Some(slot)
            && matches!(
                prev.verb,
                Verb::Flip | Verb::Vanish | Verb::Fly | Verb::Appear
            )
    }) {
        return None;
    }
    let front = (front_name, front_place);
    if matches!(
        step.key,
        Some(MoveKey {
            verb: Verb::Vanish,
            from: Some(ZoneName::Battlefield),
            to: Some(ZoneName::Exile),
            ..
        })
    ) {
        exile_return_check(script, after_script, slot, front, span, i, step)
    } else if step.verb == Verb::Flip {
        flip_check(script, after_script, slot, front, span, i, step)
    } else {
        None
    }
}

fn exile_return_check(
    script: &ScriptRecord,
    after_script: &Script,
    slot: usize,
    (front_name, front_place): (&str, FramePlace),
    (script_start, script_end): (u64, u64),
    i: usize,
    exile: &StepRecord,
) -> Option<FaceCheck> {
    let (rel_ret, returned) = script.steps[i + 1..].iter().enumerate().find(|(_, next)| {
        next.subject == Some(slot)
            && matches!(
                next.key,
                Some(MoveKey {
                    verb: Verb::Fly | Verb::Appear,
                    from: Some(ZoneName::Exile),
                    to: Some(ZoneName::Battlefield),
                    ..
                })
            )
    })?;
    let returned_obj = after_script
        .beats
        .get(returned.beat)
        .and_then(|beat| beat.get(returned.index))
        .and_then(|s| s.act.object())?;
    let back_name = returned_obj.name.as_deref()?;
    let back_place = battlefield_place(returned_obj)?;
    if back_name == front_name {
        return None;
    }
    let before_until = script.real(exile.to)?;
    let after_from = script.real(returned.from)?;
    let after_until = next_change_start(script, i + 1 + rel_ret, slot).unwrap_or(script_end);
    Some(FaceCheck {
        slot,
        script_start,
        before_until,
        after_from,
        after_until,
        front_name: front_name.to_owned(),
        front_place,
        back_name: back_name.to_owned(),
        back_place,
        step_desc: returned.describe(),
    })
}

fn flip_check(
    script: &ScriptRecord,
    after_script: &Script,
    slot: usize,
    (front_name, front_place): (&str, FramePlace),
    (script_start, script_end): (u64, u64),
    i: usize,
    flip: &StepRecord,
) -> Option<FaceCheck> {
    let flipped_obj = after_script
        .beats
        .get(flip.beat)
        .and_then(|beat| beat.get(flip.index))
        .and_then(|s| s.act.object())?;
    let back_name = flipped_obj.name.as_deref()?;
    let back_place = battlefield_place(flipped_obj)?;
    if back_name == front_name {
        return None;
    }
    let mid = script.real(flip.from + flip.to.saturating_sub(flip.from) / 2)?;
    let after_until = next_change_start(script, i, slot).unwrap_or(script_end);
    Some(FaceCheck {
        slot,
        script_start,
        before_until: mid,
        after_from: mid.saturating_add(1),
        after_until,
        front_name: front_name.to_owned(),
        front_place,
        back_name: back_name.to_owned(),
        back_place,
        step_desc: flip.describe(),
    })
}

fn next_change_start(script: &ScriptRecord, after_step: usize, slot: usize) -> Option<u64> {
    script.steps[after_step + 1..]
        .iter()
        .find(|next| {
            next.subject == Some(slot)
                && matches!(
                    next.verb,
                    Verb::Flip | Verb::Vanish | Verb::Fly | Verb::Appear
                )
        })
        .and_then(|next| script.real(next.from))
        .map(|t| t.saturating_sub(1))
}

/// Checks every active face-preservation expectation on `frame` at `at`.
pub fn check_frame(checks: &[FaceCheck], frame: &Frame, at: u64, faults: &mut Vec<Fault>) {
    for check in checks {
        let (expected_name, expected_place, phase) =
            if at >= check.script_start && at < check.before_until {
                (&check.front_name, check.front_place, "before")
            } else if at >= check.after_from && at <= check.after_until {
                (&check.back_name, check.back_place, "after")
            } else {
                continue;
            };
        let Some(index) = card_of(frame, check.slot) else {
            continue;
        };
        let resolved = &frame.resolved[index as usize];
        let drawn_name = frame.name(resolved.name);
        if drawn_name != expected_name.as_str() || resolved.place != expected_place {
            let subject = Subject {
                locator: locator_of(frame, index),
                rect: bounds(resolved),
            };
            faults.push(Fault {
                rule: Rule::StepShown,
                elements: vec![subject],
                at,
                message: format!(
                    "showed \"{drawn_name}\" at {:?} {phase} {}, expected \"{expected_name}\" at {:?}",
                    resolved.place, check.step_desc, expected_place,
                ),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kit_frame::frame::{ElementId, FrameBuilder, NameRef, Resolved, Role, StateBits};
    use kit_ui::input::Tier;
    use vellum_protocol::protocol::{RowName, Side};

    fn one_card_frame(slot: usize, name: &str, place: FramePlace) -> Frame {
        let mut frame = Frame::with_capacity(1, 0, 256);
        let mut builder =
            FrameBuilder::new(&mut frame, Tier::Baseline, glam::Vec2::new(63.0, 88.0));
        builder.resolved(
            name,
            Resolved {
                id: ElementId(u32::try_from(slot).unwrap()),
                parent: u32::MAX,
                role: Role::Card,
                name: NameRef::default(),
                place,
                pose: None,
                corners: [glam::Vec2::ZERO; 4],
                depth: 0.0,
                opacity: 1.0,
                clip: None,
                interactive: false,
                state: StateBits(0),
                face: None,
                count: 1,
                annotations: Default::default(),
            },
        );
        builder.finish();
        frame
    }

    #[test]
    fn face_check_flags_early_back_face_and_passes_preserved_sequence() {
        let creatures: FramePlace = Place::Card {
            zone: ZoneName::Battlefield,
            side: Side::OPPONENT,
            row: Some(RowName::Creatures),
        }
        .into();
        let others: FramePlace = Place::Card {
            zone: ZoneName::Battlefield,
            side: Side::OPPONENT,
            row: Some(RowName::Others),
        }
        .into();
        let check = FaceCheck {
            slot: 4,
            script_start: 3_476,
            before_until: 5_673,
            after_from: 5_673,
            after_until: 6_073,
            front_name: "Jace, Vryn's Prodigy".to_owned(),
            front_place: creatures,
            back_name: "Jace, Telepath Unbound".to_owned(),
            back_place: others,
            step_desc: "step:26.7.0 (fly)".to_owned(),
        };

        let before_ok = one_card_frame(4, "Jace, Vryn's Prodigy", creatures);
        let mut faults = Vec::new();
        check_frame(&[check], &before_ok, 3_500, &mut faults);
        assert!(faults.is_empty(), "expected no fault, got {faults:?}");

        let early_back = one_card_frame(4, "Jace, Telepath Unbound", others);
        let check = FaceCheck {
            slot: 4,
            script_start: 3_476,
            before_until: 5_673,
            after_from: 5_673,
            after_until: 6_073,
            front_name: "Jace, Vryn's Prodigy".to_owned(),
            front_place: creatures,
            back_name: "Jace, Telepath Unbound".to_owned(),
            back_place: others,
            step_desc: "step:26.7.0 (fly)".to_owned(),
        };
        check_frame(&[check], &early_back, 3_500, &mut faults);
        assert_eq!(faults.len(), 1);
        assert_eq!(faults[0].rule, Rule::StepShown);
    }
}
