use beryl_protocol::{GameUpdate, SessionId};
use game_probe::story::{Body, Story};
use glam::Vec2;
use kit_frame::frame::{Frame, Resolved, Role};
use kit_probe::agent::checks::reachable;

use crate::common::{MS, empty_frame, frame, show};
use crate::verbs_point::regular_context;

fn card(frame: &Frame, slot: u32) -> &Resolved {
    frame
        .resolved
        .iter()
        .find(|element| element.role == Role::Card && element.id.0 == slot)
        .expect("the fixture card is drawn")
}

#[test]
fn a_released_card_waiting_to_fly_covers_table_input() {
    let fixture = include_str!("../fixtures/cycling-after-release.story");
    let Body::Table(story) = Story::parse(fixture).expect("a cycling fixture").body else {
        panic!("expected a table story");
    };
    let [before, after] = story.views.as_slice() else {
        panic!("expected the views before and after cycling");
    };
    let mut show = show();
    let mut scratch = empty_frame();
    let session = SessionId(1);
    show.push(
        Box::new(GameUpdate {
            session,
            view: before.clone(),
        }),
        Vec::new(),
    );
    let drawn = frame(&mut show, &mut scratch, 0);
    let island = card(&drawn, 273);
    assert!(island.interactive);
    let over = island.corners.into_iter().sum::<Vec2>() / 4.0;

    show.carry_card(262, over, MS);
    assert_eq!(show.release_card(None), Some(262));
    let script = after.script.as_ref().expect("cycling has a script");
    show.push(
        Box::new(GameUpdate {
            session,
            view: after.clone(),
        }),
        script.timing.clone(),
    );
    let waiting = frame(&mut show, &mut scratch, 2 * MS);
    let sandbar = card(&waiting, 262);
    let center = sandbar.corners.into_iter().sum::<Vec2>() / 4.0;
    assert!(
        center.distance(over) < 1.0,
        "the discard waits over the Island"
    );
    let faults = reachable(&waiting, &regular_context());
    assert!(faults.is_empty(), "{faults:?}");
    assert!(!card(&waiting, 273).interactive);

    let settled = frame(&mut show, &mut scratch, 2_000 * MS);
    assert!(show.settled());
    assert!(card(&settled, 273).interactive);
}
