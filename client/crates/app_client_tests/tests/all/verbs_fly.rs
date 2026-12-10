//! Native flights keep their start and end placements, stay continuous, and show cards
//! as they travel between zones.

use crate::common::{MS, empty_frame, frame, show, window};
use app_client::driver::{Duration, Mode, Moment, Page, Recording};
use game_play::play::Show;
use game_play::play::record::ScriptRecord;
use game_probe::agent::steps::{no_jumps, rest_equals_placement, step_times};
use game_table::table::Window;
use kit_base::pose::{Pose, Segment};
use kit_probe::agent::Rule;
use kit_space::motion::pose_at;
use kit_ui::input::Size;
use std::sync::Arc;
use vellum_card_records::{TokenMakers, fixture_message};
use vellum_protocol::GameUpdate;
use vellum_protocol::ipc::FixtureMessage;
use vellum_protocol::protocol::{CardType, Keyword, ObjectId, Side, StackItem, Why, ZoneName};
use vellum_protocol::script::{Act, Curve, Room, StepTiming, Table, Verb, time_script};
use vellum_protocol::testing::{ScriptBuilder, ViewBuilder, timing};

#[path = "data_reload.rs"]
mod data_reload;

/// The cards of each side that the flights move.
#[derive(Clone, Copy)]
struct Hands {
    land: ObjectId,
    spell: ObjectId,
    other: ObjectId,
    /// A creature spell on the stack.
    resolving: ObjectId,
}

/// A table with a library, a hand of a land and two spells, two lands, and a creature spell on
/// the stack for each side, with a reset script.
fn table() -> (GameUpdate, [Hands; 2]) {
    let mut builder = ViewBuilder::new();
    let mut hands = Vec::new();
    for side in [Side::YOU, Side::OPPONENT] {
        for _ in 0..5 {
            builder.card(ZoneName::Library, side, "Island");
        }
        let land = builder.card(ZoneName::Hand, side, "Plains");
        land.types = vec![CardType::Land];
        let land = land.slot;
        let spell = builder.card(ZoneName::Hand, side, "Counterspell").slot;
        let other = builder.card(ZoneName::Hand, side, "Memory Lapse").slot;
        for name in ["Island", "Plains"] {
            builder.card(ZoneName::Battlefield, side, name).types = vec![CardType::Land];
        }
        let resolving = builder.card(ZoneName::Stack, side, "Serra Angel");
        resolving.types = vec![CardType::Creature];
        hands.push(Hands {
            land,
            spell,
            other,
            resolving: resolving.slot,
        });
    }
    builder.script(ScriptBuilder::reset().build());
    (builder.update(), [hands[0], hands[1]])
}

/// A flight with a controlled duration for tests that override the session's timing.
fn timed(case: &str, duration: f64, delay: f64, curve: Curve, room: bool) -> StepTiming {
    StepTiming {
        case: Some(case.to_owned()),
        delay,
        curve,
        room: if room {
            Room::For { ms: 170.0 }
        } else {
            Room::Step
        },
        ..timing(duration)
    }
}

/// The view after the card in `slot` flies from `from` into `zone`, with that one step.
fn flown(
    before: &GameUpdate,
    slot: ObjectId,
    from: ZoneName,
    zone: ZoneName,
    why: Why,
) -> GameUpdate {
    let mut view = before.view.clone();
    let object = view
        .objects
        .iter_mut()
        .find(|o| o.slot == slot)
        .expect("the card is on the table");
    object.zone = zone;
    if object.name.is_none() {
        object.name = Some("Plains".to_owned());
    }
    let object = object.clone();
    let side = object.controller;
    let player = match side {
        Side::YOU => view.players.you_mut(),
        Side::OPPONENT => view.players.at_mut(Side::OPPONENT),
        _ => unreachable!("two seats"),
    };
    view.stack
        .retain(|item| !matches!(item, StackItem::Spell { slot: s, .. } if *s == slot));
    let item = match zone {
        ZoneName::Battlefield => {
            view.battlefield.push(slot);
            None
        }
        ZoneName::Graveyard => {
            player.graveyard.push(slot);
            None
        }
        ZoneName::Stack => {
            let item = StackItem::Spell {
                slot,
                targets: Vec::new(),
                x: 0,
                paid: Vec::new(),
                count: 1,
            };
            view.stack.push(item.clone());
            Some(item)
        }
        _ => None,
    };
    view.script = Some(
        ScriptBuilder::default()
            .beat([Act::Fly {
                from,
                why,
                object,
                at: None,
                item,
                origin: None,
            }])
            .build(),
    );
    GameUpdate {
        session: before.session,
        view,
    }
}

#[test]
fn the_hosts_flight_arc_moves_the_card_in_the_frame() {
    let (before, [mine, _]) = table();
    let mut after = flown(
        &before,
        mine.spell,
        ZoneName::Hand,
        ZoneName::Graveyard,
        Why::Discard,
    );
    after.view.script.as_mut().unwrap().timing =
        vec![timed("discard", 165.0, 0.0, Curve::EaseOut, true)];
    let recording = Arc::new(Recording(vec![
        FixtureMessage::game_update(&before),
        FixtureMessage::game_update(&after),
    ]));
    let at_middle = |data| {
        let mut page = Page::new(
            data,
            Arc::clone(&recording),
            Side::YOU,
            window(1440.0, 900.0).size,
        )
        .unwrap();
        let flight = page
            .steps()
            .into_iter()
            .find(|step| step.verb == Verb::Fly)
            .unwrap();
        let locator = format!("card #{}", mine.spell.0);
        let band_at = |page: &mut Page, at| {
            page.seek(&Moment::At(Duration(at))).unwrap();
            let frame = page.frame();
            let card = frame
                .resolved
                .iter()
                .find(|node| node.id.0 == u32::from(mine.spell.0) && node.pose.is_some())
                .expect("the flight's card is in the scene");
            kit_frame::frame::PaintBand::of(card)
        };
        assert_eq!(
            band_at(&mut page, flight.middle),
            kit_frame::frame::PaintBand::Moving
        );
        let bounds = page.find(&locator).rect;
        assert_eq!(
            band_at(&mut page, flight.to),
            kit_frame::frame::PaintBand::Table
        );
        bounds
    };
    let mut data = (*crate::test_data::data()).clone();
    data.verbs.fly.arc = 0.0;
    let flat = at_middle(Arc::new(data.clone()));
    data.verbs.fly.arc = 55.0;
    assert_ne!(flat, at_middle(Arc::new(data)));
}

/// A recording show that has taken `before` and then `after`, played frame by frame at 60 Hz
/// until both have ended.
fn played(before: &GameUpdate, after: &GameUpdate, timings: Vec<StepTiming>) -> Show {
    played_in(before, after, timings, window(1440.0, 900.0))
}

/// `played`, in `window`.
fn played_in(
    before: &GameUpdate,
    after: &GameUpdate,
    timings: Vec<StepTiming>,
    window: Window,
) -> Show {
    let mut show = show();
    show.resize(window);
    show.record();
    show.push(Box::new(before.clone()), Vec::new());
    show.push(Box::new(after.clone()), timings);
    let mut scratch = empty_frame();
    let mut now = 0;
    frame(&mut show, &mut scratch, now);
    while !show.settled() && now < 5_000 * MS {
        now += 16 * MS;
        frame(&mut show, &mut scratch, now);
    }
    assert!(show.settled(), "the scripts end");
    show
}

/// The flight's script record, the last the show was given.
fn flight(show: &Show) -> &ScriptRecord {
    show.history().last().expect("the flight was recorded")
}

/// When the flight's one step begins and ends, on its script's clock.
fn span(show: &Show) -> (u64, u64) {
    let step = &flight(show).steps[0];
    (step.from, step.to)
}

/// Where the card in `slot` is at `t` on the flight's script's clock, as its segments have it.
fn pose(show: &Show, slot: usize, t: u64) -> Pose {
    let segments: Vec<Segment> = flight(show)
        .track(slot)
        .iter()
        .map(|record| record.segment)
        .collect();
    assert!(
        !segments.is_empty(),
        "card #{slot} moves in the flight's script"
    );
    pose_at(&segments, t)
}

/// No segment or step check finds a fault in any script the show played.
fn clean(show: &Show, case: &str) {
    for script in show.history() {
        let found: Vec<_> = no_jumps(script)
            .into_iter()
            .chain(rest_equals_placement(script))
            .chain(step_times(script))
            .collect();
        assert!(found.is_empty(), "{case}: {found:?}");
    }
}

/// Each flight with the timing the session sends for its script.
fn cases() -> Vec<(&'static str, GameUpdate, GameUpdate, Vec<StepTiming>)> {
    let (before, [mine, theirs]) = table();
    [
        (
            "land played",
            mine.land,
            ZoneName::Hand,
            ZoneName::Battlefield,
            Why::Play,
        ),
        (
            "opponent land played",
            theirs.land,
            ZoneName::Hand,
            ZoneName::Battlefield,
            Why::Play,
        ),
        (
            "discard",
            mine.spell,
            ZoneName::Hand,
            ZoneName::Graveyard,
            Why::Discard,
        ),
        (
            "opponent discard",
            theirs.spell,
            ZoneName::Hand,
            ZoneName::Graveyard,
            Why::Discard,
        ),
        (
            "own spell cast",
            mine.spell,
            ZoneName::Hand,
            ZoneName::Stack,
            Why::Cast,
        ),
        (
            "opponent spell cast",
            theirs.spell,
            ZoneName::Hand,
            ZoneName::Stack,
            Why::Cast,
        ),
        (
            "permanent resolves",
            mine.resolving,
            ZoneName::Stack,
            ZoneName::Battlefield,
            Why::Resolve,
        ),
        (
            "opponent permanent resolves",
            theirs.resolving,
            ZoneName::Stack,
            ZoneName::Battlefield,
            Why::Resolve,
        ),
        (
            "opponent flyer resolves",
            theirs.resolving,
            ZoneName::Stack,
            ZoneName::Battlefield,
            Why::Resolve,
        ),
    ]
    .into_iter()
    .map(|(case, slot, from, to, why)| {
        let mut before = before.clone();
        if case == "opponent flyer resolves" {
            before
                .view
                .objects
                .iter_mut()
                .find(|object| object.slot == slot)
                .expect("the flyer is on the stack")
                .keywords
                .push(Keyword::Flying);
        }
        let after = flown(&before, slot, from, to, why);
        let script = after.view.script.as_ref().expect("a flight script");
        let timings = time_script(script, &Table::of(&before.view));
        (case, before, after, timings)
    })
    .collect()
}

#[test]
fn every_case_plays_to_its_placement_with_no_jump_for_its_time() {
    for (case, before, after, timings) in cases() {
        let show = played(&before, &after, timings);
        clean(&show, case);
    }
}

#[test]
fn a_cast_travels_from_either_hand_to_the_stack() {
    for (case, before, after, timings) in cases()
        .into_iter()
        .filter(|(case, ..)| case.ends_with("spell cast"))
    {
        let show = played(&before, &after, timings);
        let slot = flight(&show).steps[0].subject.expect("a card flies");
        let (start, end) = span(&show);
        let camera = show.table().camera();
        let point = |at| camera.to_screen(pose(&show, slot, at).position);
        let from = point(start);
        let way = point(end) - from;
        let progress = (point(u64::midpoint(start, end)) - from).dot(way);
        assert!(
            progress > 0.0 && progress < way.length_squared(),
            "{case}: the spell travels from its hand toward the stack"
        );
        let placement = show.table().placement(&after.view, &[]);
        let rest = placement.get(flight_slot(&after)).expect("on the stack");
        assert_eq!(pose(&show, slot, end), rest.pose, "{case}");
    }
}

#[test]
fn a_resolving_permanent_rises_above_its_ends_before_landing() {
    let (_, before, after, timings) = cases()
        .into_iter()
        .find(|(name, ..)| *name == "permanent resolves")
        .expect("the case");
    let show = played(&before, &after, timings);
    let slot = flight(&show).steps[0].subject.expect("a card flies");
    let (start, end) = span(&show);
    let camera = show.table().camera();
    let height = |at| camera.to_screen(pose(&show, slot, at).position).y;
    let highest_end = height(start).min(height(end));
    assert!(
        (start..end)
            .step_by(usize::try_from(MS).expect("small"))
            .any(|at| height(at) < highest_end),
        "the card rises above the stack and its battlefield slot"
    );
}

/// The same resolving card fits in an ordinary window and a window with a top inset.
/// The generic on-screen check can pass a partially visible card, so inspect all four
/// corners here, including while the card is turning between waypoints.
#[test]
fn a_resolving_permanent_stays_below_the_top_safe_area() {
    for (case, before, after, timings) in cases()
        .into_iter()
        .filter(|(case, ..)| case.ends_with("resolves"))
    {
        for window in [window(1440.0, 900.0), window_inset(220.0)] {
            let show = played_in(&before, &after, timings.clone(), window);
            let slot = flight(&show).steps[0].subject.expect("a card flies");
            let (start, end) = span(&show);
            let camera = show.table().camera();
            let edge = window.safe_area.top;
            for at in (start..end)
                .step_by(usize::try_from(MS).expect("small"))
                .chain([end])
            {
                let (corners, _) = camera.card_box(&pose(&show, slot, at));
                let top = corners
                    .iter()
                    .map(|corner| corner.y)
                    .fold(f32::INFINITY, f32::min);
                assert!(
                    top >= edge - 0.1,
                    "{case}: the card reaches {top}, above the safe area's top at {edge}, at {at}"
                );
            }
        }
    }
}

/// A 1440 by 900 window whose safe area begins `top` points below its top.
fn window_inset(top: f32) -> Window {
    let mut window = window(1440.0, 900.0);
    window.safe_area.top = top;
    window
}

/// The opponent's land moves down and right out of their hand before returning to the land row.
#[test]
fn the_opponents_land_swings_out_before_it_lands() {
    let (_, before, after, timings) = cases()
        .into_iter()
        .find(|(name, ..)| *name == "opponent land played")
        .expect("the case");
    let show = played(&before, &after, timings);
    let slot = flight(&show).steps[0].subject.expect("a card flies");
    let (start, end) = span(&show);
    let camera = show.table().camera();
    let point = |at| camera.to_screen(pose(&show, slot, at).position);
    let from = point(start);
    let to = point(end);
    assert!(
        (start..end)
            .step_by(usize::try_from(MS).expect("small"))
            .any(|at| {
                let card = point(at);
                card.x > from.x.max(to.x) && card.y > from.y
            }),
        "the land swings out to the right of its hand and battlefield slots"
    );
    let placement = show.table().placement(&after.view, &[]);
    let rest = placement
        .get(flight_slot(&after))
        .map(|rest| rest.pose)
        .expect("a place");
    assert_eq!(pose(&show, slot, end), rest, "it ends at its placement");
}

fn flight_slot(after: &GameUpdate) -> ObjectId {
    let script = after.view.script.as_ref().expect("a script");
    match &script.beats[0][0].act {
        Act::Fly { object, .. } => object.slot,
        _ => unreachable!("a flight"),
    }
}

/// The hand closes in the time the session gives it while the cast is still in flight.
#[test]
fn the_hand_closes_up_before_the_cast_reaches_the_stack() {
    let (_, before, after, timings) = cases()
        .into_iter()
        .find(|(name, ..)| *name == "own spell cast")
        .expect("the case");
    let (_, [mine, _]) = table();
    let Room::For { ms } = timings[0].room else {
        panic!("the session gives the hand its own time to close");
    };
    let regroup = u64::try_from(std::time::Duration::from_secs_f64(ms / 1000.0).as_nanos())
        .expect("the regroup fits the playback clock");
    let show = played(&before, &after, timings);
    let (start, end) = span(&show);
    assert!(end - start > regroup, "the cast outlasts the room");
    let placement = show.table().placement(&after.view, &[]);
    let script = flight(&show);
    let moved: Vec<usize> = [mine.land, mine.other]
        .into_iter()
        .map(|slot| usize::from(slot.0))
        .filter(|&slot| !script.track(slot).is_empty())
        .collect();
    assert!(!moved.is_empty(), "a card of the hand moves to close up");
    for slot in moved {
        let id = ObjectId(u16::try_from(slot).expect("a slot"));
        let rest = placement
            .get(id)
            .map(|rest| rest.pose)
            .expect("in the hand");
        assert_ne!(
            pose(&show, slot, start + regroup / 2),
            rest,
            "card #{slot} on its way"
        );
        assert_eq!(
            pose(&show, slot, start + regroup),
            rest,
            "card #{slot} at rest"
        );
    }
}

/// A resize in the middle of a thrown flight leaves the card where it was at that instant: as it
/// shrinks off the stack, aloft, and on its way down.
#[test]
fn a_resize_in_mid_throw_keeps_the_pose() {
    for at in [350, 450, 700] {
        let (_, before, after, timings) = cases()
            .into_iter()
            .find(|(name, ..)| *name == "permanent resolves")
            .expect("the case");
        let mut show = show();
        show.push(Box::new(before), Vec::new());
        show.push(Box::new(after.clone()), timings);
        let mut scratch = empty_frame();
        frame(&mut show, &mut scratch, 0);
        let slot = usize::from(flight_slot(&after).0);
        let at = at * MS;
        frame(&mut show, &mut scratch, at);
        let was = show.pose(slot, at).expect("in flight");
        show.resize(window(2560.0, 1080.0));
        frame(&mut show, &mut scratch, at);
        let now = show.pose(slot, at).expect("in flight");
        assert!(
            was.position.distance(now.position) < 1e-2
                && was.rotation.dot(now.rotation).abs() > 1.0 - 1e-5
                && (was.scale - now.scale).abs() < 1e-4,
            "the card does not jump at {} ms: {was:?} became {now:?}",
            at / MS
        );
    }
}

/// A card played from the middle of a ten-card hand onto the table is seen for its whole
/// flight, as "every step shown" asks. Each card of a hand faces the camera a little nearer the
/// eye than the one before it, so a card that flew along the straight line from its place would
/// start behind the cards to its right and stay mostly covered by them for half its flight.
#[test]
fn a_card_played_from_the_middle_of_a_big_hand_is_seen_as_it_flies() {
    let mut builder = ViewBuilder::new();
    for _ in 0..5 {
        builder.card(ZoneName::Library, Side::YOU, "Island");
    }
    let mut played = None;
    for index in 0..10 {
        let card = builder.card(ZoneName::Hand, Side::YOU, "Plains");
        card.types = vec![CardType::Land];
        if index == 4 {
            played = Some(card.slot);
        }
    }
    builder
        .card(ZoneName::Battlefield, Side::YOU, "Island")
        .types = vec![CardType::Land];
    builder.script(ScriptBuilder::reset().build());
    let before = builder.update();
    let played = played.expect("the hand has a fifth card");
    let mut after = flown(
        &before,
        played,
        ZoneName::Hand,
        ZoneName::Battlefield,
        Why::Play,
    );
    after
        .view
        .script
        .as_mut()
        .expect("the flight has a script")
        .timing = vec![timed("land played", 315.0, 0.0, Curve::EaseIn, true)];
    let size = Size {
        width: 2560.0,
        height: 1080.0,
    };
    let unseen = unseen_steps(&before, &after, Side::YOU, size);
    assert!(unseen.is_empty(), "{unseen:?}");
}

/// The "every step shown" faults of a recording of `before` and then `after`, played from
/// `seat` in a window of `size` and checked at every tick. A flight's fault says its card was
/// seen in fewer than `audit.seen` of the frames it flies in.
fn unseen_steps(before: &GameUpdate, after: &GameUpdate, seat: Side, size: Size) -> Vec<String> {
    let window = Window {
        size,
        ..Window::default()
    };
    unseen_steps_in(before, after, seat, window)
}

/// The "every step shown" faults of `unseen_steps`, in `window` with its safe area.
fn unseen_steps_in(
    before: &GameUpdate,
    after: &GameUpdate,
    seat: Side,
    window: Window,
) -> Vec<String> {
    let mut messages = vec![
        FixtureMessage::game_update(before),
        FixtureMessage::game_update(after),
    ];
    messages.insert(0, fixture_message(&messages, TokenMakers::NONE));
    let mut page = Page::in_window(
        crate::test_data::data(),
        Recording(messages).into(),
        seat,
        window,
    )
    .expect("the views can be read");
    page.check_all(Mode::EveryTick)
        .faults
        .into_iter()
        .filter(|fault| fault.rule == Rule::StepShown)
        .map(|fault| fault.message)
        .collect()
}

/// The opponent's discard is seen for at least `audit.seen` of its flight in every desktop
/// window. Their hand is held mostly above the window and their graveyard lies at its top right,
/// so a flight along its own line in the table's space, between ends at very different depths,
/// curves above the top edge on the window, where the card turns edge-on as it turns face up.
#[test]
fn the_opponents_discard_is_seen_as_it_flies_to_their_graveyard() {
    let mut builder = ViewBuilder::new();
    for side in [Side::YOU, Side::OPPONENT] {
        for _ in 0..5 {
            builder.card(ZoneName::Library, side, "Island");
        }
    }
    // A full hand, face down to the viewer, so that the second card from the left flies far
    // across the top of the window and turns over on its way.
    let mut discarded = None;
    for index in 0..7 {
        let card = builder.card(ZoneName::Hand, Side::OPPONENT, "Island");
        card.name = None;
        if index == 1 {
            discarded = Some(card.slot);
        }
    }
    builder.script(ScriptBuilder::reset().build());
    let before = builder.update();
    let discarded = discarded.expect("the hand has a second card");
    let mut after = flown(
        &before,
        discarded,
        ZoneName::Hand,
        ZoneName::Graveyard,
        Why::Discard,
    );
    after
        .view
        .script
        .as_mut()
        .expect("the flight has a script")
        .timing = vec![timed("opponent discard", 475.0, 0.0, Curve::EaseOut, true)];
    // The card comes back from the graveyard into the hand, as dredge brings one back.
    let mut returned = flown(
        &after,
        discarded,
        ZoneName::Graveyard,
        ZoneName::Hand,
        Why::Return,
    );
    returned
        .view
        .players
        .at_mut(Side::OPPONENT)
        .graveyard
        .retain(|slot| *slot != discarded);
    let script = returned
        .view
        .script
        .as_mut()
        .expect("the return has a script");
    script.timing = vec![timed("return", 400.0, 0.0, Curve::EaseOut, true)];
    let mut discarded_before = after.clone();
    discarded_before.view.script = Some(ScriptBuilder::reset().build());
    for (width, height) in [
        (1440.0, 900.0),
        (1600.0, 900.0),
        (1920.0, 1080.0),
        (2560.0, 1080.0),
    ] {
        let size = Size { width, height };
        let unseen = unseen_steps(&before, &after, Side::YOU, size);
        assert!(unseen.is_empty(), "discard at {width}x{height}: {unseen:?}");
        let unseen = unseen_steps(&discarded_before, &returned, Side::YOU, size);
        assert!(unseen.is_empty(), "return at {width}x{height}: {unseen:?}");
    }
}

/// Seven cards drawn at once into a hand of one on a phone are each seen as they fly. The hand
/// makes room for all eight at the start, so it takes a second row above its first, and that row
/// stands in the viewer's strip right of their library: each card is seen as it leaves the
/// library rather than starting under the hand. The drawn cards are named, so that they fly
/// face up as the viewer's own draws do.
#[test]
fn seven_cards_drawn_into_a_narrow_window_hand_are_each_seen_as_they_fly() {
    let mut builder = ViewBuilder::new();
    for _ in 0..10 {
        builder.card(ZoneName::Library, Side::YOU, "Plains");
    }
    builder.card(ZoneName::Hand, Side::YOU, "Island");
    builder.script(ScriptBuilder::reset().build());
    let before = builder.update();
    let mut view = before.view.clone();
    let mut flights = Vec::new();
    for _ in 0..7 {
        let slot = view
            .players
            .you_mut()
            .library
            .pop()
            .expect("the library has a card");
        let object = view
            .objects
            .iter_mut()
            .find(|object| object.slot == slot)
            .expect("the card is on the table");
        object.zone = ZoneName::Hand;
        object.name = Some("Plains".to_owned());
        flights.push(Act::Fly {
            from: ZoneName::Library,
            why: Why::Draw,
            object: object.clone(),
            at: None,
            item: None,
            origin: None,
        });
    }
    let mut script = ScriptBuilder::default();
    script.beat(flights);
    let mut script = script.build();
    script.timing = time_script(&script, &Table::of(&before.view));
    view.script = Some(script);
    let after = GameUpdate {
        session: before.session,
        view,
    };
    let size = Size {
        width: 393.0,
        height: 759.0,
    };
    let window = Window {
        size,
        scale: 3.0,
        safe_area: crate::test_data::data()
            .profiles
            .for_size(size)
            .test_safe_area(),
        ..Window::default()
    };
    let unseen = unseen_steps_in(&before, &after, Side::YOU, window);
    assert!(unseen.is_empty(), "{unseen:?}");
}
