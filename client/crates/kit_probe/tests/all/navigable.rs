//! The "navigable" check on hand-written stories: the focus keys reach every interactive
//! target, and Confirm's press at a target's press point reaches it.

use kit_probe::agent::navigable::navigable;
use kit_probe::agent::{Context, Fault, Rule};
use kit_probe::story::{Player, Story};
use kit_scene::focus_search::initial;
use kit_scene::targets::{Group, Scope, Target, focus_targets, no_table};

/// The frame of `story` at its start, its focus targets, and the faults "navigable" finds when
/// `change` has been applied to the targets.
fn faults(story: &str, change: impl FnOnce(&mut Vec<Target>)) -> Vec<Fault> {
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
fn a_control_centred_on_another_is_never_reached() {
    // The inner button's centre is the outer one's, so no move key goes from one to the other,
    // and a group key lands on the one with the lower id.
    let faults = faults(
        concat!(
            "story element 360x240 desktop\n",
            "button \"Outer\" #1 100,100 120x60 interactive | fill=#272b32ff\n",
            "  button \"Inner\" #2 140,115 40x30 interactive | fill=#444444ff\n",
        ),
        |_| {},
    );
    assert_eq!(faults.len(), 1, "{faults:#?}");
    assert_eq!(faults[0].rule, Rule::Navigable);
    assert!(
        faults[0]
            .message
            .starts_with("no focus key reaches button \"Inner\""),
        "{}",
        faults[0].message
    );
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
