//! The "navigable" check on hand-written stories: the focus keys reach every interactive
//! target, and Confirm's press at a target's press point reaches it.

use kit_probe::agent::navigable::{clipped_focus, navigable};
use kit_probe::agent::{Context, Fault, Rule};
use kit_probe::story::{Player, Story};
use kit_scene::focus_search::initial;
use kit_scene::targets::{Group, Scope, Target, focus_targets, no_table};

fn scene(story: &str) -> (Player, Context) {
    let story: Story = story.parse().expect("a valid story");
    let window = crate::stories::window_for(&story);
    let data = crate::test_data::data();
    let profile = data.profiles.for_size(window.size);
    let context = Context {
        size_class: profile.size_class,
        checks: profile.checks,
        audit: data.audit,
        size: window.size,
        safe_area: window.safe_area,
        at: 0,
    };
    let mut player = Player::new(&story, window, data).expect("the story plays");
    player.stub_atlas();
    (player, context)
}

/// The frame of `story` at its start, its focus targets, and the faults "navigable" finds when
/// `change` has been applied to the targets.
fn faults(story: &str, change: impl FnOnce(&mut Vec<Target>)) -> Vec<Fault> {
    let (mut player, context) = scene(story);
    let frame = player.frame();
    let mut targets = focus_targets(frame, Scope::Screen, &no_table);
    change(&mut targets);
    let first = initial(&targets, Group::Edge, |_| true, None);
    navigable(frame, &targets, first, &context)
}

/// Three buttons in a row and a panel drawn over the right half of the last.
const ROW: &str = concat!(
    "story element 360x240 desktop\n",
    "button \"Back\" #1 12,90 90x48 interactive | fill=#272b32ff\n",
    "button \"Next\" #2 120,90 90x48 interactive | fill=#272b32ff\n",
    "button \"Done\" #3 228,90 90x48 interactive | fill=#272b32ff\n",
    "region \"Panel\" #4 273,60 80x120 | fill=#101010ff\n",
);

#[test]
fn every_target_reached_and_pressed_has_no_fault() {
    assert_eq!(faults(ROW, |_| {}), Vec::new());
}

#[test]
fn a_press_point_under_a_panel_is_a_fault() {
    let faults = faults(ROW, |targets| {
        // Press "Done" at its centre, which the panel covers, rather than on its uncovered part.
        let done = (targets.iter_mut())
            .find(|target| target.id.0 == 3)
            .expect("the half-covered button is a target");
        done.press = glam::Vec2::new(273.0 + 10.0, 114.0);
    });
    assert_eq!(faults.len(), 1, "{faults:#?}");
    assert_eq!(faults[0].rule, Rule::Navigable);
    assert!(
        faults[0].message.contains("reaches region \"Panel\""),
        "{}",
        faults[0].message
    );
}

#[test]
fn a_control_centred_on_another_is_reached_from_it() {
    // The inner button's centre is the outer one's. Moves between controls with the same
    // centre go in id order, so Right from the outer button reaches the inner one.
    let faults = faults(
        concat!(
            "story element 360x240 desktop\n",
            "button \"Outer\" #1 100,100 120x60 interactive | fill=#272b32ff\n",
            "  button \"Inner\" #2 140,115 40x30 interactive | fill=#444444ff\n",
        ),
        |_| {},
    );
    assert!(faults.is_empty(), "{faults:#?}");
}

#[test]
fn a_row_centred_on_its_list_is_reached_by_list_navigation() {
    let faults = faults(
        concat!(
            "story element 360x240 desktop\n",
            "list \"Choices\" #1 100,100 120x60 interactive\n",
            "  button \"Only choice\" #2 100,100 120x60 interactive | fill=#272b32ff\n",
        ),
        |_| {},
    );
    assert_eq!(faults, Vec::new());
}

#[test]
fn the_entire_highlighted_row_must_fit_even_when_its_center_is_reachable() {
    let (mut player, context) = scene(ROW);
    let mut frame = player.frame().clone();
    let back = frame
        .resolved
        .iter_mut()
        .find(|element| element.id.0 == 1)
        .unwrap();
    let id = back.id;
    let mut clip = kit_scene::hit::bounds(back);
    clip.height -= 12.0;
    back.clip = Some(clip);
    let fault = clipped_focus(&frame, id, &context).unwrap();
    assert_eq!(fault.rule, Rule::Navigable);
    assert!(fault.message.contains("Back"), "{fault:?}");
    assert!(clipped_focus(player.frame(), id, &context).is_none());
}
