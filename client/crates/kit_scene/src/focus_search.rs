//! Where the focus keys move focus among the targets of one frame (`targets::focus_targets`):
//! to the nearest target in a direction, to the next or a numbered group, and where focus
//! starts when nothing is focused. Every function takes plain values and returns an index
//! into the list it was given, so the host's focus keys and the interface checks agree.
//!
//! Every result is deterministic: when two targets score the same, the one whose group comes
//! first in the group order wins, then the one with the lower element id, so the order of the
//! list never changes the answer.

use glam::Vec2;
use kit_base::geometry::Rect;
use kit_base::ids::ElementId;

use crate::targets::{Group, Target};

/// A direction a move key points in, on screen (up is towards the top of the window).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// How much one point of sideways offset costs against one point of distance along the
/// direction. Above 1, so that a target almost straight ahead beats a nearer one far to the
/// side.
const SIDEWAYS: f32 = 2.0;

/// How much one point of sideways offset costs against one point of vertical distance when
/// stepping between rows inside one table group. Below 0.5, so a card moving between two rows
/// beats the row beyond it while aligned rows still pick the nearest column.
const ROW_SIDEWAYS: f32 = 0.25;

/// The widest horizontal-to-vertical ratio accepted when stepping up or down inside one table
/// group (or among the edge controls) to a target that shares part of `from`'s column (their boxes overlap horizontally).
/// A target that shares none of the column is accepted only within 45 degrees, so Up from a
/// card does not jump to a pile far to the side of it.
const ROW_SLOPE: f32 = 2.0;

/// The index of the target that a move in `direction` from `from` lands on, or `None` when
/// there is none that way or nothing is focused (the caller then uses `initial`).
///
/// First it looks at the targets of `from`'s group whose rectangles overlap `from`'s and whose
/// centre lies within 45 degrees of the direction, and takes the one whose centre is least far
/// along it. Cards crowded into a row or crossing during an animation overlap, and there the
/// score below would let one neighbour win every move towards both, so that no key reached the
/// other. Overlapping targets with the same centre, such as two cards moving together, are taken
/// in id order: Right and Down go to the next, Left and Up to the previous. Other groups are left
/// out, so that a card of a chooser drawn over the table never moves to a table card partly
/// hidden behind it.
///
/// Then it looks in `from`'s own group at the targets in the same row or column: horizontally
/// those whose centre lies within 45 degrees of the direction, such as the next card of a hand
/// fan. Vertically within a table group it takes those within 45 degrees or, when they share
/// part of `from`'s column, within `ROW_SLOPE`, and scores them with `ROW_SIDEWAYS`, so that a
/// card moving between two rows beats the aligned card in the row beyond it. If there is none,
/// it looks at every target whose centre lies beyond `from`'s centre that way, in any group,
/// which reaches the neighbouring group. The score is the distance along the direction plus a
/// weight (`SIDEWAYS` unless stated above) times the sideways offset, lowest first.
#[must_use]
pub fn nearest(targets: &[Target], from: Option<&Target>, direction: Direction) -> Option<usize> {
    let from = from?;
    if let Some(index) = overlapping(targets, from, direction) {
        return Some(index);
    }
    let origin = centre(from);
    let offsets = |target: &Target| {
        let delta = centre(target) - origin;
        match direction {
            Direction::Up => (-delta.y, delta.x.abs()),
            Direction::Down => (delta.y, delta.x.abs()),
            Direction::Left => (-delta.x, delta.y.abs()),
            Direction::Right => (delta.x, delta.y.abs()),
        }
    };
    let best = |sideways_weight: f32, accept: &dyn Fn(&Target, f32, f32) -> bool| {
        best_by(targets, |target| {
            if same(target, from) {
                return None;
            }
            let (along, sideways) = offsets(target);
            (along > 0.0 && accept(target, along, sideways))
                .then_some(along + sideways_weight * sideways)
        })
    };
    // Edge controls stack in rows too: a prompt's number stepper sits between two full-width
    // buttons, and its off-centre "More" button, with "Less" disabled, must not be skipped.
    let row_vertical = matches!(from.group, Group::Table(_) | Group::Edge)
        && matches!(direction, Direction::Up | Direction::Down);
    if row_vertical {
        best(ROW_SIDEWAYS, &|target, along, sideways| {
            target.group == from.group
                && (sideways <= along
                    || (shares_column(target, from) && sideways < ROW_SLOPE * along))
        })
    } else {
        best(SIDEWAYS, &|target, along, sideways| {
            target.group == from.group && sideways <= along
        })
    }
    .or_else(|| best(SIDEWAYS, &|_, _, _| true))
}

/// The overlapping target a move in `direction` from `from` lands on first (`nearest`).
fn overlapping(targets: &[Target], from: &Target, direction: Direction) -> Option<usize> {
    let origin = centre(from);
    let forward = matches!(direction, Direction::Right | Direction::Down);
    let key = |target: &Target| target.id;
    let ahead = |target: &Target| {
        let delta = centre(target) - origin;
        let (along, sideways) = match direction {
            Direction::Up => (-delta.y, delta.x.abs()),
            Direction::Down => (delta.y, delta.x.abs()),
            Direction::Left => (-delta.x, delta.y.abs()),
            Direction::Right => (delta.x, delta.y.abs()),
        };
        let coincident = delta == Vec2::ZERO && (key(target) > key(from)) == forward;
        ((along > 0.0 && sideways <= along) || coincident).then_some((along.max(0.0), sideways))
    };
    (targets.iter().enumerate())
        .filter(|(_, target)| target.group == from.group && target.id != from.id)
        .filter(|(_, target)| overlap(target.rect, from.rect))
        .filter_map(|(index, target)| ahead(target).map(|score| (index, score)))
        .min_by(|(a, (a_along, a_sideways)), (b, (b_along, b_sideways))| {
            let (a, b) = (key(&targets[*a]), key(&targets[*b]));
            let order = if forward { a.cmp(&b) } else { b.cmp(&a) };
            a_along
                .total_cmp(b_along)
                .then_with(|| a_sideways.total_cmp(b_sideways))
                .then(order)
        })
        .map(|(index, _)| index)
}

/// Whether two rectangles share some area.
fn overlap(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

/// The index of the target that the next group key (or, if not `forward`, the previous one)
/// lands on: the target nearest to `from`'s rectangle in the next group that has any targets,
/// in group order, going round from the last group to the first. With nothing focused it is
/// the first target of the first group, or of the last. `None` when the list is empty.
#[must_use]
pub fn next_group(targets: &[Target], from: Option<&Target>, forward: bool) -> Option<usize> {
    let after = |group: Group| match from {
        None => true,
        Some(from) if forward => group > from.group,
        Some(from) => group < from.group,
    };
    let pick = |group: Option<Group>| group.and_then(|group| enter(targets, from, group));
    let groups = targets.iter().map(|target| target.group);
    if forward {
        pick(groups.clone().filter(|&group| after(group)).min()).or_else(|| pick(groups.min()))
    } else {
        pick(groups.clone().filter(|&group| after(group)).max()).or_else(|| pick(groups.max()))
    }
}

/// The index of the target that the key for table group `number` lands on: the target of
/// `Group::Table(number)` nearest to `from`'s rectangle, or its first with nothing focused.
/// `None`, so that focus stays where it is, when that group has no targets.
#[must_use]
pub fn jump_group(targets: &[Target], from: Option<&Target>, number: u8) -> Option<usize> {
    enter(targets, from, Group::Table(number))
}

/// The index of the target focus starts on when a move key is pressed with nothing focused:
/// the first target of `hand` that `pressable` accepts (in the list's order, which is tree
/// order), else the target whose id is `primary` (the main action button), else the first
/// target. `None` when the list is empty.
#[must_use]
pub fn initial(
    targets: &[Target],
    hand: Group,
    pressable: impl Fn(&Target) -> bool,
    primary: Option<ElementId>,
) -> Option<usize> {
    (targets.iter())
        .position(|target| target.group == hand && pressable(target))
        .or_else(|| primary.and_then(|id| targets.iter().position(|target| target.id == id)))
        .or_else(|| (!targets.is_empty()).then_some(0))
}

/// The index of the target focus moves to when the target `lost` is no longer listed, as when
/// a card it was on leaves its zone: the target of `lost`'s group whose centre is nearest to
/// where `lost` was. `None` when that group has no targets left; the caller then chooses where
/// focus goes, such as the main action button.
#[must_use]
pub fn replace(targets: &[Target], lost: &Target) -> Option<usize> {
    enter(targets, Some(lost), lost.group)
}

/// The target of `group` that focus lands on when it enters the group from `from`: the one
/// whose centre is nearest to `from`'s, or with nothing focused the first in the list.
fn enter(targets: &[Target], from: Option<&Target>, group: Group) -> Option<usize> {
    let Some(from) = from else {
        return targets.iter().position(|target| target.group == group);
    };
    let origin = centre(from);
    best_by(targets, |target| {
        (target.group == group).then(|| centre(target).distance(origin))
    })
}

/// The index of the target with the lowest score, among those `score` gives one, with ties
/// going to the earlier group and then to the lower id.
fn best_by(targets: &[Target], score: impl Fn(&Target) -> Option<f32>) -> Option<usize> {
    let key = |target: &Target| (target.group, target.id);
    (targets.iter().enumerate())
        .filter_map(|(index, target)| score(target).map(|score| (index, score)))
        .min_by(|(a, a_score), (b, b_score)| {
            (a_score.total_cmp(b_score)).then_with(|| key(&targets[*a]).cmp(&key(&targets[*b])))
        })
        .map(|(index, _)| index)
}

/// Whether two entries name the same target: the same element in the same place.
fn same(a: &Target, b: &Target) -> bool {
    a.id == b.id && a.place == b.place
}

/// Whether the two targets' boxes overlap horizontally, so one lies partly above the other.
fn shares_column(a: &Target, b: &Target) -> bool {
    a.rect.x < b.rect.x + b.rect.width && b.rect.x < a.rect.x + a.rect.width
}

fn centre(target: &Target) -> Vec2 {
    let rect = target.rect;
    Vec2::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}

#[cfg(test)]
mod tests {
    use kit_base::geometry::Rect;
    use kit_frame::frame::Place;

    use super::*;

    const HAND: Group = Group::Table(1);
    const MINE: Group = Group::Table(2);
    const STACK: Group = Group::Table(3);
    const THEIRS: Group = Group::Table(4);

    fn target(id: u32, group: Group, x: f32, y: f32, width: f32, height: f32) -> Target {
        Target {
            id: ElementId(id),
            place: Place::named("table"),
            index: id,
            rect: Rect {
                x,
                y,
                width,
                height,
            },
            press: Vec2::new(x + width / 2.0, y + height / 2.0),
            group,
            interactive: true,
        }
    }

    /// A 1440 by 900 table: a hand fan of four overlapping cards along the bottom, curving
    /// up towards its middle; your side of the table with a ragged upper row of two above a
    /// lower row of three; the stack between the two sides at the right; the opponent's
    /// side of two at the top; and the main action button at the bottom right.
    fn table() -> Vec<Target> {
        vec![
            target(1, HAND, 500.0, 760.0, 100.0, 140.0),
            target(2, HAND, 560.0, 752.0, 100.0, 140.0),
            target(3, HAND, 620.0, 752.0, 100.0, 140.0),
            target(4, HAND, 680.0, 760.0, 100.0, 140.0),
            target(10, MINE, 560.0, 450.0, 90.0, 120.0),
            target(11, MINE, 700.0, 450.0, 90.0, 120.0),
            target(12, MINE, 400.0, 600.0, 90.0, 120.0),
            target(13, MINE, 600.0, 600.0, 90.0, 120.0),
            target(14, MINE, 900.0, 600.0, 90.0, 120.0),
            target(20, STACK, 1150.0, 380.0, 120.0, 60.0),
            target(30, THEIRS, 560.0, 100.0, 90.0, 120.0),
            target(31, THEIRS, 700.0, 100.0, 90.0, 120.0),
            target(40, Group::Edge, 1340.0, 840.0, 80.0, 40.0),
        ]
    }

    /// The id of the target a move from the target with id `from` lands on.
    fn step(targets: &[Target], from: u32, direction: Direction) -> Option<u32> {
        let from = targets.iter().find(|target| target.id.0 == from);
        nearest(targets, from, direction).map(|index| targets[index].id.0)
    }

    #[test]
    fn a_hand_fan_moves_left_and_right() {
        let table = table();
        assert_eq!(step(&table, 1, Direction::Right), Some(2));
        assert_eq!(step(&table, 2, Direction::Right), Some(3));
        assert_eq!(step(&table, 3, Direction::Left), Some(2));
        // The fan's curve puts the middle cards higher, but moving along it stays in the hand.
        assert_eq!(step(&table, 3, Direction::Right), Some(4));
        // Past the hand's left end there is nothing in the hand or any group further left.
        assert_eq!(step(&table, 1, Direction::Left), Some(12));
    }

    #[test]
    fn up_from_the_hand_reaches_your_side_and_down_comes_back() {
        let table = table();
        assert_eq!(step(&table, 2, Direction::Up), Some(13));
        assert_eq!(step(&table, 13, Direction::Down), Some(3));
    }

    #[test]
    fn a_ragged_side_moves_between_its_rows() {
        let table = table();
        // From the left of the lower row, up reaches the nearer upper object, though it is to
        // the right.
        assert_eq!(step(&table, 12, Direction::Up), Some(10));
        assert_eq!(step(&table, 13, Direction::Up), Some(10));
        // The far right of the lower row has nothing above within its column; the nearest is
        // chosen.
        assert_eq!(step(&table, 14, Direction::Up), Some(11));
        assert_eq!(step(&table, 11, Direction::Down), Some(13));
        assert_eq!(step(&table, 12, Direction::Right), Some(13));
        assert_eq!(step(&table, 10, Direction::Right), Some(11));
    }

    #[test]
    fn the_stack_sits_between_the_sides() {
        let table = table();
        // A target in the same group and row comes before a nearer one in another group.
        assert_eq!(step(&table, 11, Direction::Right), Some(14));
        assert_eq!(step(&table, 14, Direction::Right), Some(20));
        assert_eq!(step(&table, 20, Direction::Up), Some(31));
        assert_eq!(step(&table, 20, Direction::Left), Some(11));
        let order = |from| {
            let from = table.iter().find(|target| target.id.0 == from);
            next_group(&table, from, true).map(|index| table[index].id.0)
        };
        assert_eq!(order(11), Some(20));
        assert_eq!(order(20), Some(31));
    }

    #[test]
    fn group_keys_land_nearest_to_where_focus_was() {
        let table = table();
        let at = |id: u32| table.iter().find(|target| target.id.0 == id);
        let id = |index: Option<usize>| index.map(|index| table[index].id.0);
        assert_eq!(id(next_group(&table, at(4), true)), Some(13));
        assert_eq!(id(next_group(&table, at(1), false)), Some(40));
        assert_eq!(id(next_group(&table, at(40), true)), Some(4));
        assert_eq!(id(next_group(&table, None, true)), Some(1));
        assert_eq!(id(next_group(&table, None, false)), Some(40));
        assert_eq!(id(jump_group(&table, at(14), 4)), Some(31));
        assert_eq!(id(jump_group(&table, None, 2)), Some(10));
        assert_eq!(next_group(&[], None, true), None);
    }

    #[test]
    fn an_empty_group_keeps_focus_where_it_is() {
        let table = table();
        let from = table.iter().find(|target| target.id.0 == 2);
        assert_eq!(jump_group(&table, from, 5), None);
        // With the stack empty, the next group after your side is the opponent's.
        let empty: Vec<Target> = (table.iter().copied())
            .filter(|target| target.group != STACK)
            .collect();
        let from = empty.iter().find(|target| target.id.0 == 11);
        let next = next_group(&empty, from, true).map(|index| empty[index].id.0);
        assert_eq!(next, Some(31));
    }

    #[test]
    fn focus_starts_on_a_pressable_hand_card_else_the_main_button() {
        let table = table();
        let id = |index: Option<usize>| index.map(|index| table[index].id.0);
        let playable = |target: &Target| target.id.0 >= 3;
        assert_eq!(
            id(initial(&table, HAND, playable, Some(ElementId(40)))),
            Some(3)
        );
        assert_eq!(
            id(initial(&table, HAND, |_| false, Some(ElementId(40)))),
            Some(40)
        );
        assert_eq!(id(initial(&table, HAND, |_| false, None)), Some(1));
        assert_eq!(initial(&[], HAND, |_| true, None), None);
    }

    #[test]
    fn a_lost_target_gives_way_to_the_nearest_of_its_group() {
        let table = table();
        let id = |index: Option<usize>| index.map(|index| table[index].id.0);
        // A hand card between the second and third leaves the hand.
        let lost = target(5, HAND, 600.0, 752.0, 100.0, 140.0);
        assert_eq!(id(replace(&table, &lost)), Some(3));
        let alone = target(6, Group::Table(5), 600.0, 752.0, 100.0, 140.0);
        assert_eq!(replace(&table, &alone), None);
    }

    #[test]
    fn equal_scores_give_the_same_answer_in_either_order() {
        // Two targets the same distance above, one each side, in different groups, and two
        // in one group the same distance to the right.
        let forward = vec![
            target(1, HAND, 500.0, 500.0, 100.0, 100.0),
            target(7, THEIRS, 400.0, 300.0, 100.0, 100.0),
            target(6, MINE, 600.0, 300.0, 100.0, 100.0),
            target(9, HAND, 700.0, 400.0, 100.0, 100.0),
            target(8, HAND, 700.0, 600.0, 100.0, 100.0),
        ];
        let mut reverse = forward.clone();
        reverse.reverse();
        for direction in [Direction::Up, Direction::Right] {
            let up = |targets: &[Target]| step(targets, 1, direction);
            assert_eq!(up(&forward), up(&reverse));
        }
        assert_eq!(step(&forward, 1, Direction::Up), Some(6));
        assert_eq!(step(&forward, 1, Direction::Right), Some(8));
        let jump = |targets: &[Target]| {
            let from = targets.iter().find(|target| target.id.0 == 6);
            next_group(targets, from, true).map(|index| targets[index].id.0)
        };
        assert_eq!(jump(&forward), jump(&reverse));
    }

    #[test]
    fn two_cards_in_the_same_place_are_both_reached() {
        // Two hand cards moving together share one box, with a third card to their right.
        let cards = vec![
            target(10, HAND, 500.0, 400.0, 100.0, 140.0),
            target(11, HAND, 500.0, 400.0, 100.0, 140.0),
            target(12, HAND, 700.0, 400.0, 100.0, 140.0),
        ];
        assert_eq!(step(&cards, 10, Direction::Right), Some(11));
        assert_eq!(step(&cards, 11, Direction::Right), Some(12));
        assert_eq!(step(&cards, 11, Direction::Left), Some(10));
        assert_eq!(step(&cards, 12, Direction::Left), Some(10));
        assert_eq!(step(&cards, 10, Direction::Left), None);
    }

    #[test]
    fn a_card_crowded_into_a_row_is_reached_from_its_neighbours() {
        // A card entering a crowded row sits a little above it, overlapping the two cards it
        // falls between. A move along the row from either side stops on it.
        let row = vec![
            target(87, MINE, 660.0, 326.0, 53.0, 63.0),
            target(23, MINE, 691.0, 307.0, 53.0, 64.0),
            target(91, MINE, 701.0, 334.0, 73.0, 45.0),
        ];
        assert_eq!(step(&row, 87, Direction::Right), Some(23));
        assert_eq!(step(&row, 23, Direction::Right), Some(91));
        assert_eq!(step(&row, 91, Direction::Left), Some(23));
        assert_eq!(step(&row, 23, Direction::Left), Some(87));
    }

    #[test]
    fn a_card_moving_between_rows_is_reached_vertically() {
        // Two hand rows on a narrow screen with a card moving between them, offset sideways
        // from the columns directly above and below.
        let targets = vec![
            target(1, HAND, 40.0, 560.0, 90.0, 120.0),
            target(2, HAND, 150.0, 560.0, 90.0, 120.0),
            target(3, HAND, 260.0, 560.0, 90.0, 120.0),
            target(4, HAND, 95.0, 625.0, 90.0, 120.0),
            target(5, HAND, 40.0, 700.0, 90.0, 120.0),
            target(6, HAND, 150.0, 700.0, 90.0, 120.0),
            target(7, HAND, 260.0, 700.0, 90.0, 120.0),
        ];
        // Horizontal moves stay on the top and bottom rows.
        assert_eq!(step(&targets, 1, Direction::Right), Some(2));
        assert_eq!(step(&targets, 2, Direction::Right), Some(3));
        assert_eq!(step(&targets, 5, Direction::Right), Some(6));
        assert_eq!(step(&targets, 6, Direction::Right), Some(7));
        // Vertical moves between the rows land on the moving card instead of skipping over it.
        assert_eq!(step(&targets, 1, Direction::Down), Some(4));
        assert_eq!(step(&targets, 2, Direction::Down), Some(4));
        assert_eq!(step(&targets, 5, Direction::Up), Some(4));
        assert_eq!(step(&targets, 6, Direction::Up), Some(4));
        // Farther columns still step directly between the aligned rows.
        assert_eq!(step(&targets, 3, Direction::Down), Some(7));
        assert_eq!(step(&targets, 7, Direction::Up), Some(3));
    }

    #[test]
    fn up_does_not_jump_to_a_pile_far_to_the_side() {
        // Two chosen cards side by side in a chooser and a small pile far up and to the right,
        // all in one table group, with an opponent's permanent straight above. The pile shares
        // no part of either card's column and lies more than 45 degrees off vertical, so Up
        // leaves the group for the permanent instead of landing on the pile.
        let piles = Group::Table(6);
        let targets = vec![
            target(1, piles, 593.0, 222.0, 200.0, 280.0),
            target(2, piles, 807.0, 222.0, 200.0, 280.0),
            target(3, piles, 1239.0, 15.0, 65.0, 63.0),
            target(4, THEIRS, 860.0, 100.0, 95.0, 108.0),
        ];
        assert_eq!(step(&targets, 2, Direction::Up), Some(4));
        assert_eq!(step(&targets, 2, Direction::Left), Some(1));
    }

    #[test]
    fn overlapping_prefers_aligned_target_over_diagonal_tie() {
        // A two-row stack fan where the top-right card (#1) sits directly above the bottom-right
        // card (#3) and diagonally from the card beside it (#2). Both Down from #1 and Right from
        // #2 must land on #3 instead of cycling between #1 and #2 by element id.
        let targets = vec![
            target(1, STACK, 841.0, 170.0, 145.0, 203.0),
            target(2, STACK, 811.0, 200.0, 145.0, 203.0),
            target(3, STACK, 841.0, 200.0, 145.0, 203.0),
        ];
        assert_eq!(step(&targets, 1, Direction::Down), Some(3));
        assert_eq!(step(&targets, 2, Direction::Right), Some(3));
    }
}
