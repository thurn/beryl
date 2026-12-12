//! Navigable (docs/vellum-3d.md, "Interface checks"): the focus keys reach every target a
//! pointer can press, and Confirm, which presses a target at its press point, reaches it there.
//!
//! The check reads the list of focus targets (`kit_scene::targets::focus_targets`) rather than
//! the frame alone, because which targets are listed depends on the modal scope, which only the
//! owner of the layer knows. The list already leaves out what a pointer cannot press by design,
//! such as a card covered 90 percent or more, so everything left in it that is interactive must
//! be reached.

use std::collections::{BTreeMap, BTreeSet};

use super::checks::{fault, subject};
use super::fault::{Context, Fault, Rule};
use kit_frame::frame::{ElementId, Frame, Place, Role};
use kit_scene::focus_search::{Direction, jump_group, nearest, next_group};
use kit_scene::hit::{Overlaps, bounds, contains, hit, hit_with_overlaps, is_within};
use kit_scene::targets::{Group, Target};

/// A pointer may press the visible part of a scrolled row. A shown keyboard
/// or controller highlight needs the whole control, even when the visible
/// part still includes the press point. Look in the frame because the target
/// list can already have dropped a row that scrolled completely out of sight.
#[must_use]
pub fn clipped_focus(frame: &Frame, id: ElementId, context: &Context) -> Option<Fault> {
    let (index, element) = frame
        .resolved
        .iter()
        .enumerate()
        .find(|(_, element)| element.place == Place::Layer && element.id == id)?;
    let clip = element.clip?;
    if contains(clip, bounds(element)) {
        return None;
    }
    let control = subject(frame, index as u32);
    Some(fault(
        Rule::Navigable,
        context,
        format!(
            "{} has focus outside its clip ({})",
            control.describe(),
            super::fault::rect_text(clip)
        ),
        vec![control],
    ))
}

/// The faults of `frame` whose focus targets in the current scope are `targets`: a fault for
/// each interactive target that no sequence of focus keys reaches from where focus starts, and
/// one for each interactive target whose press point a press would not reach.
///
/// With nothing focused, a move key reaches `initial`. Group keys can also start focus at the
/// first target of a group. From each target it reaches, the search tries the four move keys,
/// the next and previous group keys and every numbered group key. The flat layer's list
/// navigation can also move through the rows of a list from another row or the list itself.
#[must_use]
pub fn navigable(
    frame: &Frame,
    targets: &[Target],
    initial: Option<usize>,
    context: &Context,
) -> Vec<Fault> {
    navigable_with_overlaps(frame, targets, initial, context, None)
}

/// [`navigable`], reusing a spatial overlap index already built for `frame` (or for its
/// resting copy when `frame.lifted` is non-empty outside a modal sheet).
#[must_use]
pub fn navigable_with_overlaps(
    frame: &Frame,
    targets: &[Target],
    initial: Option<usize>,
    context: &Context,
    overlaps: Option<&Overlaps>,
) -> Vec<Fault> {
    let mut faults = Vec::new();
    if targets.is_empty() {
        return faults;
    }
    // Outside a modal sheet, focus targets are listed with lifted cards in the hand fan.
    let resting;
    let frame = if !frame.lifted.is_empty() && targets[0].group != Group::Sheet {
        let mut copy = frame.clone();
        copy.swap_lifted();
        resting = copy;
        &resting
    } else {
        frame
    };
    let reached = reached_targets(frame, targets, initial);
    for (target, reached) in targets.iter().zip(reached) {
        let index = target.index;
        if !frame.resolved[index as usize].interactive {
            continue;
        }
        if !reached {
            let subject = subject(frame, index);
            faults.push(fault(
                Rule::Navigable,
                context,
                format!("no focus key reaches {}", subject.describe()),
                vec![subject],
            ));
            continue;
        }
        let pressed = match overlaps {
            Some(overlaps) => hit_with_overlaps(frame, overlaps, target.press),
            None => hit(frame, target.press),
        };
        // Even when several cards form one target, the press point belongs to its first member.
        if pressed.is_some_and(|at| is_within(frame, at, index)) {
            continue;
        }
        let mut subjects = vec![subject(frame, index)];
        let message = match pressed {
            Some(other) => {
                subjects.push(subject(frame, other));
                format!(
                    "a press at the focus press point ({:.0},{:.0}) of {} reaches {}",
                    target.press.x,
                    target.press.y,
                    subjects[0].describe(),
                    subjects[1].describe()
                )
            }
            None => format!(
                "a press at the focus press point ({:.0},{:.0}) of {} reaches nothing",
                target.press.x,
                target.press.y,
                subjects[0].describe()
            ),
        };
        faults.push(fault(Rule::Navigable, context, message, subjects));
    }
    faults
}

/// The targets reached by navigation starting with no focus.
fn reached_targets(frame: &Frame, targets: &[Target], initial: Option<usize>) -> Vec<bool> {
    let numbers: BTreeSet<u8> = targets
        .iter()
        .filter_map(|target| match target.group {
            Group::Table(number) => Some(number),
            Group::Edge | Group::Sheet => None,
        })
        .collect();
    let keys = |from: Option<&Target>, out: &mut Vec<usize>| {
        if from.is_some() {
            for direction in [
                Direction::Up,
                Direction::Down,
                Direction::Left,
                Direction::Right,
            ] {
                out.extend(nearest(targets, from, direction));
            }
        }
        out.extend(next_group(targets, from, true));
        out.extend(next_group(targets, from, false));
        out.extend(
            numbers
                .iter()
                .filter_map(|&number| jump_group(targets, from, number)),
        );
    };
    let mut reached = vec![false; targets.len()];
    let lists: Vec<_> = targets
        .iter()
        .map(|target| row_list(frame, target.index))
        .collect();
    let mut rows = BTreeMap::<u32, Vec<usize>>::new();
    for (index, list) in lists.iter().enumerate() {
        if let Some(list) = list
            && targets[index].index != *list
        {
            rows.entry(*list).or_default().push(index);
        }
    }
    let mut queue = Vec::new();
    queue.extend(initial);
    keys(None, &mut queue);
    while let Some(index) = queue.pop() {
        if std::mem::replace(&mut reached[index], true) {
            continue;
        }
        keys(Some(&targets[index]), &mut queue);
        // Up and Down wrap through a list's rows, scrolling where needed. Once any row or
        // the list itself is reached, all the listed rows are reachable. Expand the list once.
        if let Some(rows) = lists[index].and_then(|list| rows.remove(&list)) {
            queue.extend(rows);
        }
    }
    reached
}

/// The list a target belongs to. As in `Layer::navigate`, a nested control inside a row
/// is not itself a row. A list with focus can enter its own rows.
fn row_list(frame: &Frame, index: u32) -> Option<u32> {
    let mut at = index;
    while let Some(element) = frame.resolved.get(at as usize) {
        if element.role == Role::List {
            return Some(at);
        }
        if at != index && element.interactive {
            return None;
        }
        at = element.parent;
    }
    None
}

/// How many targets "navigable" judges: the interactive ones.
#[must_use]
pub fn judged(frame: &Frame, targets: &[Target]) -> usize {
    targets
        .iter()
        .filter(|target| frame.resolved[target.index as usize].interactive)
        .count()
}
