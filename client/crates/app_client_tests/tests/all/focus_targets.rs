//! The focus targets of a table (`Client::focus_targets`): every card, pile and player is a
//! target in the group of its place, whether or not a press can play it now; the cards a press
//! treats as one (a crowded row drawn as one pile, a creature and the aura tucked under it) are
//! one target; and a hand card the pointer raises keeps the rectangle it has resting in the fan.

use std::collections::BTreeMap;

use app_client::driver::{Page, Recording};
use game_probe::story::{Body, Story};
use kit_base::data::profiles::SizeClass;
use kit_frame::frame::{ElementId, Frame, Role};
use kit_scene::hit::{contains, hit, is_within, visible_bounds};
use kit_scene::targets::{Group, Target};
use kit_ui::input::{Size, Window};
use vellum_protocol::protocol::Side;

/// The same table in a story for each layout, so that the interface checks see it in both.
const REGULAR: &str = include_str!("../../../game_table/stories/focus-targets-desktop.story");
const COMPACT: &str = include_str!("../../../game_table/stories/focus-targets-phone.story");

const HAND: Group = Group::Table(1);
const YOURS: Group = Group::Table(2);
const STACK: Group = Group::Table(3);
const THEIRS: Group = Group::Table(4);
const PLAYERS: Group = Group::Table(5);
const PILES: Group = Group::Table(6);

/// The slots of the snapcaster, the aura on it, the phone's lands and the opponent's tokens.
const SNAPCASTER: u32 = 10;
const RANCOR: u32 = 12;
const LANDS: [u32; 2] = [13, 14];
const SOLDIERS: std::ops::Range<u32> = 20..32;

/// The story at rest in a regular window or a compact portrait one, with the safe area the
/// interface checks give it.
fn page(layout: SizeClass) -> Page {
    let story = match layout {
        SizeClass::Compact => COMPACT,
        SizeClass::Regular => REGULAR,
    };
    let Body::Table(table) = Story::parse(story).expect("the story parses").body else {
        panic!("focus-targets is a table story");
    };
    let size = match layout {
        SizeClass::Compact => Size {
            width: 393.0,
            height: 759.0,
        },
        SizeClass::Regular => Size {
            width: 1600.0,
            height: 900.0,
        },
    };
    let mut page = Page::in_window(
        crate::test_data::data(),
        Recording(table.messages()).into(),
        Side::You,
        // The safe area the interface checks give a window of this size, as a phone's notch
        // and home bar take, which leaves a phone too little room for the tokens' row.
        Window {
            size,
            size_class: Some(layout),
            safe_area: (crate::test_data::data().profiles.for_size_class(layout)).test_safe_area(),
            ..Window::default()
        },
    )
    .expect("the story opens")
    .named("focus-targets");
    page.still();
    page
}

/// How many targets each group has.
fn counts(targets: &[Target]) -> BTreeMap<Group, usize> {
    let mut counts = BTreeMap::new();
    for target in targets {
        *counts.entry(target.group).or_default() += 1;
    }
    counts
}

fn listed(targets: &[Target], id: u32) -> Option<&Target> {
    targets.iter().find(|target| target.id == ElementId(id))
}

/// Checks that a press at each card target's press point reaches that card, and describes
/// each target, for the messages of the assertions.
fn describe(frame: &Frame, targets: &[Target]) -> String {
    let mut lines = Vec::new();
    for target in targets {
        let element = &frame.resolved[target.index as usize];
        let name = frame.name(element.name);
        if element.role == Role::Card {
            let reached = hit(frame, target.press);
            assert!(
                reached.is_some_and(|at| is_within(frame, at, target.index)),
                "a press at the press point of {name} reaches {reached:?}"
            );
        }
        lines.push(format!(
            "{:?} {name} #{} {:?}",
            target.group, target.id.0, target.rect
        ));
    }
    lines.join("\n")
}

fn table_counts(targets: &[Target]) -> Vec<(Group, usize)> {
    counts(targets)
        .into_iter()
        .filter(|(group, _)| matches!(group, Group::Table(_)))
        .collect()
}

#[test]
fn a_regular_table_lists_every_object_in_its_group() {
    let mut page = page(SizeClass::Regular);
    let targets = page.focus_targets();
    let about = describe(page.frame(), &targets);
    // Five hand cards; the creature, the aura beside it, the enchantment and two lands; the
    // spell; twelve tokens and a land; both life totals; two libraries and a graveyard.
    assert_eq!(
        table_counts(&targets),
        [
            (HAND, 5),
            (YOURS, 5),
            (STACK, 1),
            (THEIRS, 13),
            (PLAYERS, 2),
            (PILES, 3)
        ],
        "{about}"
    );
    assert!(
        targets.iter().any(|target| target.group == Group::Edge),
        "the flat controls are listed too\n{about}"
    );
}

#[test]
fn a_compact_table_merges_what_one_press_reaches() {
    let mut page = page(SizeClass::Compact);
    let targets = page.focus_targets();
    let frame = page.frame();
    let about = describe(frame, &targets);
    // The tokens' crowded row is one pile, and the aura is one target with its creature.
    assert_eq!(
        table_counts(&targets),
        [
            (HAND, 5),
            (YOURS, 4),
            (STACK, 1),
            (THEIRS, 2),
            (PLAYERS, 2),
            (PILES, 3)
        ],
        "{about}"
    );
    let soldiers: Vec<&Target> = (targets.iter())
        .filter(|target| SOLDIERS.contains(&target.id.0))
        .collect();
    assert_eq!(
        soldiers.len(),
        1,
        "the collapsed row is one target\n{about}"
    );
    assert!(
        listed(&targets, RANCOR).is_none(),
        "the aura is no target of its own\n{about}"
    );
    let host = listed(&targets, SNAPCASTER).expect("the creature is a target");
    let aura = (frame.resolved.iter())
        .find(|element| element.id == ElementId(RANCOR) && element.role == Role::Card)
        .and_then(visible_bounds)
        .expect("the aura is drawn");
    assert!(
        contains(host.rect, aura),
        "the creature's target covers the aura's edge\n{about}"
    );
    // A phone's lands are too small to press by themselves, and each is still a target.
    for land in LANDS {
        let target = listed(&targets, land).expect("each land is a target");
        assert!(
            !frame.resolved[target.index as usize].interactive,
            "the phone's lands cannot be pressed\n{about}"
        );
    }
}

#[test]
fn a_raised_hand_card_keeps_its_target() {
    for layout in [SizeClass::Regular, SizeClass::Compact] {
        let mut page = page(layout);
        let rect = |targets: &[Target]| listed(targets, 2).expect("the hand card is a target").rect;
        let resting = rect(&page.focus_targets());
        page.hover("card \"Brainstorm\" #2");
        let raised = page.focus_targets();
        assert!(
            !page.frame().lifted.is_empty(),
            "{layout:?}: the pointer raises the card"
        );
        assert_eq!(rect(&raised), resting, "{layout:?}");
    }
}
