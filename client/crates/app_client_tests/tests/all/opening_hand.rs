//! The desktop opening hand stays inside the window when the opening ends right after an Undo
//! returns to the mulligan, right as a mulligan's new hand finishes dealing, or on the same tick
//! the settings sheet closes. A static fixture cannot hold multi-tick input timing on the exact
//! frame a script settles or two screen transitions before a frame draws, so these tests drive
//! `Client` directly.

use super::flat_layer::{centre, client, decision, pointer};
use app_client::Input;
use glam::Vec2;
use kit_frame::frame::{Frame, Role, StateBits};
use kit_probe::agent::{Context, Rule};
use kit_ui::input::{PointerPhase, Size};
use vellum_messages::Msg;
use vellum_protocol::GameUpdate;
use vellum_protocol::prompt::{ButtonId, ButtonKind, PromptButton, PromptView, Purpose, ShapeBody};
use vellum_protocol::protocol::{
    DecisionId, DecisionView, Kind, ObjectId, ObjectView, Side, Status, Why, ZoneName,
};
use vellum_protocol::script::{Act, Table as Played, time_script};
use vellum_protocol::testing::{self, ScriptBuilder, ViewBuilder};

const SIZE: Size = Size {
    width: 1440.0,
    height: 900.0,
};

const TICK_NS: u64 = 16_000_000;

fn mulligan_prompt() -> PromptView {
    let buttons = vec![
        PromptButton {
            id: ButtonId::Option { index: 0 },
            label: Msg::literal("Keep 7"),
            caption: Msg::default(),
            primary: true,
            enabled: true,
            kind: ButtonKind::Other,
        },
        PromptButton {
            id: ButtonId::Option { index: 1 },
            label: Msg::literal("Mulligan"),
            caption: Msg::default(),
            primary: false,
            enabled: true,
            kind: ButtonKind::Mulligan,
        },
    ];
    testing::prompt(
        Purpose::Mulligan,
        "Keep or mulligan?",
        buttons,
        ShapeBody::Mode {
            about: Vec::new(),
            selection: None,
            displays: Vec::new(),
        },
    )
}

fn deciding_mulligan(seq: u32) -> Status {
    Status::Deciding {
        decision: DecisionView {
            id: DecisionId { seq, ..decision() },
            kind: Kind::Priority,
            candidates: Vec::new(),
            resolving: None,
            prompt: Box::new(mulligan_prompt()),
            pass_to: None,
            pass_on: None,
            source: None,
            halt: false,
            cancellable: false,
            undo: 0,
            undo_depth: 0,
            refused: Vec::new(),
            acting_for: None,
            combos: Vec::new(),
        },
    }
}

fn mulligan_update(seq: u32, hand_names: &[&str]) -> (GameUpdate, Vec<ObjectId>) {
    let mut builder = ViewBuilder::new();
    builder.script(ScriptBuilder::reset().build());
    for _ in 0..5 {
        builder.card(ZoneName::Library, Side::YOU, "Plains");
        builder.card(ZoneName::Library, Side::OPPONENT, "Island");
    }
    let mut slots = Vec::new();
    for &name in hand_names {
        slots.push(builder.card(ZoneName::Hand, Side::YOU, name).slot);
    }
    let mut update = builder.update();
    update.view.turn.number = 0;
    update.view.turn.starting = Some(Side::YOU);
    update.view.status = deciding_mulligan(seq);
    (update, slots)
}

fn find_button(frame: &Frame, label: &str) -> Option<Vec2> {
    frame.resolved.iter().enumerate().find_map(|(i, element)| {
        if element.role == Role::Button && element.interactive && frame.name(element.name) == label
        {
            Some(centre(frame, i))
        } else {
            None
        }
    })
}

fn press_at(client: &mut app_client::Client, pos: Vec2) {
    client.handle(pointer(PointerPhase::Move, pos));
    client.handle(pointer(PointerPhase::Down, pos));
    client.handle(pointer(PointerPhase::Up, pos));
}

fn assert_on_screen(frame: &Frame, at: u64, context_label: &str) {
    let data = crate::test_data::data();
    let profile = data.profiles.for_size(SIZE);
    let context = Context {
        size_class: profile.size_class,
        checks: profile.checks,
        audit: data.audit,
        size: SIZE,
        safe_area: profile.test_safe_area(),
        at,
    };
    let faults: Vec<_> = game_probe::agent::check(frame, &context)
        .into_iter()
        .filter(|fault| fault.rule == Rule::OnScreen)
        .collect();
    assert!(faults.is_empty(), "{context_label} at {at}ns: {faults:#?}");
}

fn assert_hand_in_window(frame: &Frame, at: u64, context_label: &str) {
    assert_on_screen(frame, at, context_label);
    let mut found = 0;
    for (i, element) in frame.resolved.iter().enumerate() {
        if element.role == Role::Card && element.place.label() == "hand.yours" {
            found += 1;
            let pos = centre(frame, i);
            assert!(
                pos.y < SIZE.height,
                "{context_label} at {at}ns: hand card {} drawn below window at y={} (state={:?})",
                frame.name(element.name),
                pos.y,
                element.state
            );
        }
    }
    assert!(
        found >= 7,
        "{context_label} at {at}ns: expected at least 7 hand cards, got {found}"
    );
}

fn object_in(view: &vellum_protocol::PlayerView, slot: ObjectId) -> ObjectView {
    view.objects
        .iter()
        .find(|o| o.slot == slot)
        .expect("object exists")
        .clone()
}

fn with_timed_script(before: &vellum_protocol::PlayerView, after: &mut GameUpdate, acts: Vec<Act>) {
    let mut script = ScriptBuilder::default();
    for act in acts {
        script.beat([act]);
    }
    let mut script = script.build();
    script.timing = time_script(&script, &Played::of(before));
    after.view.script = Some(script);
}

fn draw_card_update(before: &GameUpdate, side: Side, turn: u16) -> GameUpdate {
    let mut after = before.clone();
    after.view.turn.number = turn;
    after.view.status = Status::Playing;
    let player = match side {
        Side::YOU => after.view.players.you_mut(),
        Side::OPPONENT => after.view.players.at_mut(Side::OPPONENT),
        _ => unreachable!("two seats"),
    };
    let card = player.library.pop().expect("player has a library card");
    let mut drawn = object_in(&after.view, card);
    drawn.zone = ZoneName::Hand;
    *after
        .view
        .objects
        .iter_mut()
        .find(|o| o.slot == card)
        .unwrap() = drawn.clone();
    with_timed_script(
        &before.view,
        &mut after,
        vec![Act::Fly {
            from: ZoneName::Library,
            why: Why::Draw,
            object: drawn,
            at: None,
            item: None,
            origin: None,
        }],
    );
    after
}

fn press_keep_once_shown(
    client: &mut app_client::Client,
    now: &mut u64,
    limit: usize,
    label: &str,
) {
    let mut pressed = false;
    for step in 0..limit {
        *now += TICK_NS;
        let frame = client.frame(*now);
        assert_on_screen(frame, *now, &format!("{label} step {step}"));
        if let Some(pos) = find_button(frame, "Keep 7") {
            let shown_in_opening = frame
                .resolved
                .iter()
                .filter(|e| {
                    e.role == Role::Card
                        && e.place.label() == "hand.yours"
                        && e.state.has(StateBits::SHOWN)
                })
                .count();
            assert_eq!(
                shown_in_opening, 7,
                "Keep 7 became pressable before the opening showed all 7 hand cards"
            );
            press_at(client, pos);
            pressed = true;
            break;
        }
    }
    assert!(pressed, "Keep 7 never became pressable ({label})");
    assert!(
        client.next_command().is_some(),
        "pressing Keep 7 should send a command ({label})"
    );
}

/// Undo after keeping returns the newest view to the turn-0 mulligan while turn-1 scripts still
/// play. When the table catches up and Keep 7 is pressed on the first tick it appears, the kept
/// hand must stay inside the window rather than sliding up from below it.
#[test]
fn undo_after_keep_keeps_hand_on_screen() {
    let mut client = client();
    let names = [
        "Plains", "Island", "Plains", "Island", "Plains", "Island", "Plains",
    ];
    let (opening, _) = mulligan_update(1, &names);
    client.handle(Input::Update(Box::new(opening.clone())));
    let mut now = 0;
    for _ in 0..10 {
        now += TICK_NS;
        assert_on_screen(client.frame(now), now, "opening");
    }

    // Keep 7: first let turn 1 settle so `played` is on turn 1 (`opening` is off and `hand_away`
    // is false), then start a second turn-1 script so turn-1 scripts are still playing when Undo
    // arrives.
    let mut turn1 = opening.clone();
    turn1.view.turn.number = 1;
    turn1.view.status = Status::Playing;
    turn1.view.script = Some(ScriptBuilder::default().build());
    client.handle(Input::Update(Box::new(turn1.clone())));
    for _ in 0..10 {
        now += TICK_NS;
        assert_on_screen(client.frame(now), now, "turn 1 settled");
    }

    let turn1_draw = draw_card_update(&turn1, Side::OPPONENT, 1);
    client.handle(Input::Update(Box::new(turn1_draw)));
    now += TICK_NS;
    assert_on_screen(client.frame(now), now, "turn 1 playing");

    // Undo back to turn-0 mulligan while the turn-1 script is still playing.
    let (undo_opening, _) = mulligan_update(2, &names);
    client.handle(Input::Update(Box::new(undo_opening.clone())));
    press_keep_once_shown(&mut client, &mut now, 120, "waiting for undo settle");

    // Session replies with turn 1 on the next tick (including a draw that refans the hand).
    let kept_turn1 = draw_card_update(&undo_opening, Side::YOU, 1);
    client.handle(Input::Update(Box::new(kept_turn1)));
    for step in 0..25 {
        now += TICK_NS;
        assert_hand_in_window(
            client.frame(now),
            now,
            &format!("after second keep step {step}"),
        );
    }
}

/// After a mulligan, when the deal script for the new hand finishes and Keep 7 is pressed on the
/// first tick it appears, the kept hand must stay inside the window rather than sliding up from
/// below it.
#[test]
fn early_keep_after_mulligan_deal_keeps_hand_on_screen() {
    let mut client = client();
    let names = [
        "Plains", "Island", "Plains", "Island", "Plains", "Island", "Plains",
    ];
    let mut builder = ViewBuilder::new();
    builder.script(ScriptBuilder::reset().build());
    let first_hand: Vec<_> = names
        .iter()
        .map(|&name| builder.card(ZoneName::Hand, Side::YOU, name).slot)
        .collect();
    let second_hand: Vec<_> = names
        .iter()
        .map(|&name| builder.card(ZoneName::Library, Side::YOU, name).slot)
        .collect();
    let mut opening = builder.update();
    opening.view.turn.number = 0;
    opening.view.turn.starting = Some(Side::YOU);
    opening.view.status = deciding_mulligan(1);
    client.handle(Input::Update(Box::new(opening.clone())));
    let mut now = 0;
    for _ in 0..10 {
        now += TICK_NS;
        assert_on_screen(client.frame(now), now, "first opening");
    }

    // Mulligan: first hand goes to library, second hand is dealt from library to hand.
    let mut dealt = opening.clone();
    dealt
        .view
        .players
        .you_mut()
        .library
        .retain(|s| !second_hand.contains(s));
    dealt
        .view
        .players
        .you_mut()
        .library
        .extend_from_slice(&first_hand);
    for obj in &mut dealt.view.objects {
        if first_hand.contains(&obj.slot) {
            obj.zone = ZoneName::Library;
        } else if second_hand.contains(&obj.slot) {
            obj.zone = ZoneName::Hand;
        }
    }
    dealt.view.players.you_mut().mulligans = 1;
    dealt.view.status = deciding_mulligan(2);
    let mut script = ScriptBuilder::default();
    script.beat(first_hand.iter().map(|&slot| Act::Fly {
        from: ZoneName::Hand,
        why: Why::Draw,
        object: object_in(&dealt.view, slot),
        at: None,
        item: None,
        origin: None,
    }));
    script.beat(second_hand.iter().map(|&slot| Act::Fly {
        from: ZoneName::Library,
        why: Why::Draw,
        object: object_in(&dealt.view, slot),
        at: None,
        item: None,
        origin: None,
    }));
    let mut script = script.build();
    script.timing = time_script(&script, &Played::of(&opening.view));
    dealt.view.script = Some(script);
    client.handle(Input::Update(Box::new(dealt.clone())));

    press_keep_once_shown(&mut client, &mut now, 400, "mulligan deal");

    let mut turn1 = dealt.clone();
    turn1.view.turn.number = 1;
    turn1.view.status = Status::Playing;
    turn1.view.script = Some(ScriptBuilder::default().build());
    client.handle(Input::Update(Box::new(turn1)));
    for step in 0..25 {
        now += TICK_NS;
        assert_hand_in_window(
            client.frame(now),
            now,
            &format!("after early keep step {step}"),
        );
    }
}

/// Closing the settings sheet while in the opening mounts the opening's card boxes with a
/// zero-length move (`Moves::into`). If the opening ends before the next frame draws, the hand
/// must drop from those boxes rather than from the hand-away position below the window.
#[test]
fn closing_settings_and_ending_opening_same_tick_keeps_hand_on_screen() {
    use kit_ui::input::{Input as DeviceInput, Key, KeyCode, KeyPhase, Modifiers};

    let mut client = client();
    let names = [
        "Plains", "Island", "Plains", "Island", "Plains", "Island", "Plains",
    ];
    let (opening, _) = mulligan_update(1, &names);
    client.handle(Input::Update(Box::new(opening.clone())));
    let mut now = 0;
    for _ in 0..10 {
        now += TICK_NS;
        let frame = client.frame(now);
        assert_on_screen(frame, now, "opening");
    }

    // Open the settings sheet so the opening's Show boxes are removed while hand_away stays true.
    let settings = find_button(client.frame(now + TICK_NS), "Settings")
        .expect("Settings button is visible in the opening");
    now += TICK_NS;
    press_at(&mut client, settings);
    now += TICK_NS;
    let frame = client.frame(now);
    assert!(
        find_button(frame, "Keep 7").is_none(),
        "Settings sheet replaces the opening screen"
    );

    // Close the settings sheet (remounts the opening boxes with length 0) and end the opening in
    // the same tick before a frame draws.
    client.handle(Input::Device(DeviceInput::Key(Key {
        code: KeyCode::Escape,
        phase: KeyPhase::Down,
        modifiers: Modifiers::default(),
    })));
    let mut turn1 = opening.clone();
    turn1.view.turn.number = 1;
    turn1.view.status = Status::Playing;
    turn1.view.script = Some(ScriptBuilder::default().build());
    client.handle(Input::Update(Box::new(turn1)));

    for step in 0..25 {
        now += TICK_NS;
        let frame = client.frame(now);
        assert_hand_in_window(
            frame,
            now,
            &format!("after settings close + keep step {step}"),
        );
    }
}

/// The smallest rectangle holding an element's corners, as (min, max).
fn bounds(corners: &[Vec2; 4]) -> (Vec2, Vec2) {
    let low = corners.iter().fold(Vec2::splat(f32::MAX), |a, &c| a.min(c));
    let high = corners.iter().fold(Vec2::splat(f32::MIN), |a, &c| a.max(c));
    (low, high)
}

/// While the AI decides whether to keep its opening hand, the opening screen is up over the
/// dimmed table and the opponent-thinking indicator shows under the AI's life orb, with no text
/// of the opening over it. It is gone once the AI has decided and the player is asked.
fn thinking_indicator_clears_the_opening_text(mut client: app_client::Client, mulligans: u8) {
    let (mut asked, _) = mulligan_update(1, &["Island"; 7]);
    asked.view.players.you_mut().mulligans = mulligans;
    client.handle(Input::Update(Box::new(asked.clone())));
    let mut now = 0;
    for _ in 0..200 {
        now += TICK_NS;
        client.frame(now);
    }
    // The player keeps, and the AI starts deciding.
    let mut update = asked;
    update.view.status = Status::Thinking;
    client.handle(Input::Update(Box::new(update)));
    let mut shown = false;
    for _ in 0..200 {
        now += TICK_NS;
        let frame = client.frame(now);
        shown = frame.resolved.iter().any(|element| {
            element.role == Role::Region && frame.name(element.name) == "Opponent thinking"
        });
        if shown {
            break;
        }
    }
    // Let the heading finish moving clear of the indicator.
    for _ in 0..60 {
        now += TICK_NS;
        client.frame(now);
    }
    let frame = client.frame(now);
    assert!(
        frame_names(frame)
            .iter()
            .any(|name| name == "opening screen"),
        "the opening screen should be up: {:?}",
        frame_names(frame)
    );
    assert!(shown, "the indicator should show while the AI mulligans");

    let indicator = frame
        .resolved
        .iter()
        .find(|element| frame.name(element.name) == "Opponent thinking")
        .expect("the indicator is drawn");
    let (low, high) = bounds(&indicator.corners);
    for element in frame.resolved.iter().filter(|e| e.role == Role::Text) {
        let (text_low, text_high) = bounds(&element.corners);
        let overlaps = text_low.x < high.x
            && low.x < text_high.x
            && text_low.y < high.y
            && low.y < text_high.y;
        assert!(
            !overlaps,
            "the text {:?} at {text_low}..{text_high} is over the indicator at {low}..{high}",
            frame.name(element.name)
        );
    }

    let (update, _) = mulligan_update(2, &["Island"; 7]);
    client.handle(Input::Update(Box::new(update)));
    now += TICK_NS * 200;
    let frame = client.frame(now);
    assert!(!frame.resolved.iter().any(|element| {
        element.role == Role::Region && frame.name(element.name) == "Opponent thinking"
    }));
}

#[test]
fn thinking_indicator_shows_while_the_ai_mulligans() {
    thinking_indicator_clears_the_opening_text(client(), 0);
}

/// After a mulligan the heading says "Mulligan to 6", the words the report found covering it.
#[test]
fn thinking_indicator_clears_the_mulligan_heading() {
    thinking_indicator_clears_the_opening_text(client(), 1);
}

#[test]
fn thinking_indicator_clears_the_opening_text_in_a_compact_window() {
    use kit_ui::input::{Input as DeviceInput, Insets};
    for (width, height) in [(393.0, 759.0), (375.0, 647.0), (430.0, 932.0)] {
        let mut client = client();
        client.handle(Input::Device(DeviceInput::Surface {
            size: Size { width, height },
            scale: 3.0,
            safe_area: Insets {
                top: 44.0,
                right: 0.0,
                bottom: 34.0,
                left: 0.0,
            },
        }));
        thinking_indicator_clears_the_opening_text(client, 1);
    }
}

fn frame_names(frame: &Frame) -> Vec<String> {
    frame
        .resolved
        .iter()
        .map(|e| frame.name(e.name).to_string())
        .collect()
}
