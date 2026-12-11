//! Press equivalents (`Page::nav` and `Page::pad`) for every pointer gesture of an engine
//! game: each test performs the gesture with navigation events or controller events and asserts
//! that the session command (or settings request, for a slider) equals what the pointer gesture
//! sends.

use app_client::command::Request;
use app_client::driver::{Duration, Page, Recording};
use app_screens::screens::settings::Message as SettingsMessage;
use game_probe::story::{Body, Story};
use glam::Vec2;
use kit_frame::frame::{Place as FramePlace, Role};
use kit_ui::element::Action;
use kit_ui::input::{Nav, PadButton, PadEvent, Size};
use vellum_messages::Msg;
use vellum_protocol::DecisionId;
use vellum_protocol::GameUpdate;
use vellum_protocol::ipc::FixtureMessage;
use vellum_protocol::prompt::{
    ButtonId, ButtonKind, ClickReply, Marked, PromptButton, PromptView, Purpose, ShapeBody, Share,
};
use vellum_protocol::protocol::{DecisionView, Kind, SessionId, Side, Status, ZoneName};
use vellum_protocol::script::{Arrow, Mark, Subject};
use vellum_protocol::testing::{self, ScriptBuilder, ViewBuilder};

const SIZE: Size = Size {
    width: 1600.0,
    height: 900.0,
};

fn decision() -> DecisionId {
    DecisionId {
        session: SessionId(1),
        seq: 7,
    }
}

fn button(id: ButtonId, label: &str, primary: bool, enabled: bool) -> PromptButton {
    PromptButton {
        id,
        label: Msg::literal(label),
        caption: Msg::default(),
        enabled,
        primary,
        kind: ButtonKind::Other,
    }
}

fn prompt(
    purpose: Purpose,
    title: &str,
    buttons: Vec<PromptButton>,
    body: ShapeBody,
) -> PromptView {
    let mut prompt = testing::prompt(purpose, title, buttons, body);
    prompt.revision = 2;
    prompt
}

fn deciding_view(builder: &ViewBuilder, prompt: PromptView) -> GameUpdate {
    let mut view = builder.build();
    view.status = Status::Deciding {
        decision: DecisionView {
            id: decision(),
            kind: Kind::Priority,
            candidates: Vec::new(),
            resolving: None,
            prompt: Box::new(prompt),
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
    };
    GameUpdate {
        session: SessionId(1),
        view,
    }
}

fn page_from(update: &GameUpdate) -> Page {
    let recording = Recording(vec![
        FixtureMessage::game_update(update),
        FixtureMessage::response("click", &ClickReply::Answered),
    ]);
    let mut page =
        Page::new(crate::test_data::data(), recording.into(), Side::YOU, SIZE).expect("page opens");
    page.still();
    page.take_commands();
    page
}

fn pad_press(page: &mut Page, button: PadButton) {
    page.pad(PadEvent::Down(button));
    page.pad(PadEvent::Up(button));
}

#[test]
fn playing_a_card_sends_the_same_command_as_clicking_it() {
    let mut builder = ViewBuilder::new();
    builder.script(ScriptBuilder::reset().build());
    let slot = builder.card(ZoneName::Hand, Side::YOU, "Opt").slot;
    let mut play = prompt(
        Purpose::Priority,
        "Play a card.",
        vec![button(ButtonId::Decline, "Pass", true, true)],
        testing::one_pick(),
    );
    play.marks = vec![Marked {
        on: Subject::Object { slot },
        mark: Mark::Eligible,
    }];
    let update = deciding_view(&builder, play);

    let mut pointer = page_from(&update);
    pointer.press(&format!("card #{slot}"));
    let expected = pointer.take_commands();
    assert_eq!(expected.len(), 1);

    let mut nav = page_from(&update);
    nav.nav(Nav::Group(1));
    nav.nav(Nav::Confirm);
    assert_eq!(nav.take_commands(), expected);

    let mut pad = page_from(&update);
    pad.nav(Nav::Group(1));
    pad_press(&mut pad, PadButton::South);
    assert_eq!(pad.take_commands(), expected);
}

fn declare_update(
    arrow: Arrow,
    title: &str,
    button_label: &str,
    yours: &str,
    theirs: &str,
) -> (GameUpdate, vellum_protocol::protocol::ObjectId) {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let mine = builder.card(ZoneName::Battlefield, Side::YOU, yours).slot;
    let opp = builder
        .card(ZoneName::Battlefield, Side::OPPONENT, theirs)
        .slot;
    let mut declare = prompt(
        Purpose::Move,
        title,
        vec![button(ButtonId::Confirm, button_label, true, true)],
        ShapeBody::Declare {
            arrow,
            pairs: Vec::new(),
            lined: true,
            aiming: Vec::new(),
        },
    );
    declare.marks = vec![
        Marked {
            on: Subject::Object { slot: mine },
            mark: Mark::Eligible,
        },
        Marked {
            on: Subject::Object { slot: opp },
            mark: Mark::Eligible,
        },
    ];
    (deciding_view(&builder, declare), mine)
}

/// A prompt that marks the opponent as a target lets the player press their life total. Its
/// element is a float over the table, which the flat layer's own focus does not hold, so
/// Confirm on it must press it where the pointer would.
#[test]
fn choosing_a_player_sends_the_same_command_as_clicking_the_life_total() {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let mut choose_target = prompt(
        Purpose::Target,
        "Choose a target.",
        vec![button(ButtonId::Cancel, "Cancel", false, true)],
        testing::one_pick(),
    );
    choose_target.marks = vec![Marked {
        on: Subject::Player {
            player: Side::OPPONENT,
        },
        mark: Mark::Eligible,
    }];
    let update = deciding_view(&builder, choose_target);

    let mut pointer = page_from(&update);
    let tree = pointer.tree();
    let life = (tree.lines())
        .find_map(|line| {
            let start = line.find("player \"Opponent")?;
            Some(
                line[start..]
                    .split_whitespace()
                    .take(3)
                    .collect::<Vec<_>>()
                    .join(" "),
            )
        })
        .expect("the opponent's life total is in the tree");
    pointer.press(&life);
    let expected = pointer.take_commands();
    assert_eq!(expected.len(), 1);

    // The group of the players has the viewer's life total first, which the prompt does not
    // let the player press, so Confirm sends nothing there; moving on finds the other.
    let mut nav = page_from(&update);
    nav.nav(Nav::Group(5));
    let mut sent = Vec::new();
    let mut seen = Vec::new();
    for step in [
        None,
        Some(Nav::Up),
        Some(Nav::Down),
        Some(Nav::Down),
        Some(Nav::Up),
    ] {
        if let Some(step) = step {
            nav.nav(step);
        }
        let focus = nav.focus().0;
        seen.push(format!("{:?}", focus.map(|f| (f.group, f.id))));
        if focus.is_some_and(|f| format!("{:?}", f.group) == "Some(Table(5))") {
            nav.nav(Nav::Confirm);
            sent = nav.take_commands();
            if !sent.is_empty() {
                break;
            }
        }
    }
    assert!(!sent.is_empty(), "focus visited {seen:?}");
    assert_eq!(sent, expected);
}

/// A card that opens a prompt of what can be done with it leaves that prompt by its decline,
/// worded as the prompt's cancel. A controller has no Escape key, so Cancel presses it.
#[test]
fn cancelling_a_prompt_a_card_opened_presses_its_cancel_button() {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let mut act = prompt(
        Purpose::Act,
        "Choose an action.",
        vec![button(ButtonId::Decline, "Cancel", false, true)],
        testing::one_pick(),
    );
    act.words.cancel = Msg::literal("Cancel");
    let update = deciding_view(&builder, act);

    let mut pointer = page_from(&update);
    pointer.press("button \"Cancel\"");
    let expected = pointer.take_commands();
    assert_eq!(expected.len(), 1);

    let mut nav = page_from(&update);
    nav.nav(Nav::Cancel);
    assert_eq!(nav.take_commands(), expected);
}

#[test]
fn declaring_attackers_and_blockers_sends_the_same_command_as_clicking() {
    let (update, attacker) = declare_update(
        Arrow::Attack,
        "Declare attackers.",
        "Attack",
        "Snapcaster Mage",
        "The Wandering Emperor",
    );
    let mut pointer = page_from(&update);
    pointer.press(&format!("card #{attacker}"));
    let expected_attacker = pointer.take_commands();
    assert_eq!(expected_attacker.len(), 1);

    let mut nav = page_from(&update);
    nav.nav(Nav::Group(2));
    for _ in 0..10 {
        if nav
            .focus()
            .0
            .is_some_and(|f| f.id.0 == u32::from(attacker.0))
        {
            break;
        }
        nav.nav(Nav::Right);
    }
    assert_eq!(nav.focus().0.map(|f| f.id.0), Some(u32::from(attacker.0)));
    nav.nav(Nav::Confirm);
    assert_eq!(nav.take_commands(), expected_attacker);

    let (update, blocker) = declare_update(
        Arrow::Block,
        "Declare blockers.",
        "Block",
        "Wall of Omens",
        "Savannah Lions",
    );
    let mut pointer = page_from(&update);
    pointer.press(&format!("card #{blocker}"));
    let expected_blocker = pointer.take_commands();
    assert_eq!(expected_blocker.len(), 1);

    let mut pad = page_from(&update);
    pad.nav(Nav::Group(2));
    for _ in 0..10 {
        if pad
            .focus()
            .0
            .is_some_and(|f| f.id.0 == u32::from(blocker.0))
        {
            break;
        }
        pad_press(&mut pad, PadButton::DPadRight);
    }
    assert_eq!(pad.focus().0.map(|f| f.id.0), Some(u32::from(blocker.0)));
    pad_press(&mut pad, PadButton::South);
    assert_eq!(pad.take_commands(), expected_blocker);
}

#[test]
fn ordering_triggers_sends_the_same_command_as_dragging() {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let order_triggers = prompt(
        Purpose::Move,
        "Order the triggers.",
        vec![button(ButtonId::Confirm, "Done", true, true)],
        ShapeBody::Order {
            items: (1..=3).map(|id| Subject::Ability { id }).collect(),
        },
    );
    let update = deciding_view(&builder, order_triggers);

    let mut pointer = page_from(&update);
    let first_rect = pointer.find("ability \"1. \"").rect();
    let last_rect = pointer.find("ability \"3. \"").rect();
    let start = Vec2::new(
        first_rect.x + first_rect.width / 2.0,
        first_rect.y + first_rect.height / 2.0,
    );
    let end = Vec2::new(
        last_rect.x + last_rect.width / 2.0 - 4.0,
        last_rect.y + last_rect.height / 2.0,
    );
    pointer.drag_between(start, end);
    let expected_triggers = pointer.take_commands();
    assert_eq!(expected_triggers.len(), 1);

    let mut nav = page_from(&update);
    let first_id = {
        let el = nav.find("ability \"1. \"");
        nav.frame().resolved[el.index as usize].id
    };
    for dir in [
        Nav::Up,
        Nav::Left,
        Nav::Down,
        Nav::Right,
        Nav::Left,
        Nav::Up,
    ] {
        if nav.focus().0.is_some_and(|f| f.id == first_id) && nav.focus().1 {
            break;
        }
        nav.nav(dir);
    }
    assert_eq!(nav.focus().0.map(|f| f.id), Some(first_id));
    assert!(nav.focus().1, "focus is shown");
    nav.nav(Nav::Confirm);
    nav.nav(Nav::Left);
    nav.nav(Nav::Left);
    nav.nav(Nav::Confirm);
    assert_eq!(nav.take_commands(), expected_triggers);

    let mut pad = page_from(&update);
    for dir in [
        PadButton::DPadUp,
        PadButton::DPadLeft,
        PadButton::DPadDown,
        PadButton::DPadRight,
        PadButton::DPadLeft,
        PadButton::DPadUp,
    ] {
        if pad.focus().0.is_some_and(|f| f.id == first_id) && pad.focus().1 {
            break;
        }
        pad_press(&mut pad, dir);
    }
    assert_eq!(pad.focus().0.map(|f| f.id), Some(first_id));
    pad_press(&mut pad, PadButton::South);
    pad_press(&mut pad, PadButton::DPadLeft);
    pad_press(&mut pad, PadButton::DPadLeft);
    pad_press(&mut pad, PadButton::South);
    assert_eq!(pad.take_commands(), expected_triggers);
}

#[test]
fn dividing_damage_with_steppers_sends_the_same_command_as_clicking() {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let c1 = builder
        .card(ZoneName::Battlefield, Side::OPPONENT, "Savannah Lions")
        .slot;
    let c2 = builder
        .card(ZoneName::Battlefield, Side::OPPONENT, "Elite Vanguard")
        .slot;
    let divide = prompt(
        Purpose::Move,
        "Distribute damage.",
        vec![button(ButtonId::Confirm, "Done", true, false)],
        ShapeBody::Divide {
            total: 4,
            left: 2,
            shares: vec![
                Share {
                    on: Subject::Object { slot: c1 },
                    amount: 1,
                },
                Share {
                    on: Subject::Object { slot: c2 },
                    amount: 1,
                },
            ],
        },
    );
    let update = deciding_view(&builder, divide);

    let mut pointer = page_from(&update);
    pointer.press(&format!("region \"share {c1}\" > button \"More\""));
    let expected = pointer.take_commands();
    assert_eq!(expected.len(), 1);

    let mut nav = page_from(&update);
    let more = nav.find(&format!("region \"share {c1}\" > button \"More\""));
    let more_id = nav.frame().resolved[more.index as usize].id;
    nav.nav(Nav::Right);
    nav.nav(Nav::Left);
    for dir in [Nav::Left, Nav::Right, Nav::Up, Nav::Down] {
        if nav.focus().0.is_some_and(|f| f.id == more_id) && nav.focus().1 {
            break;
        }
        nav.nav(dir);
    }
    assert!(
        nav.focus().0.is_some_and(|f| f.id == more_id) && nav.focus().1,
        "could not focus stepper button More ({more_id:?}): focus={:?}",
        nav.focus()
    );
    nav.nav(Nav::Confirm);
    assert_eq!(
        nav.take_commands(),
        expected,
        "after Confirm on More ({more_id:?}), focus={:?}",
        nav.focus()
    );
}

/// The session holds no state for a prompt whose body is `ShapeBody::Candidates` and refuses
/// every click on one (`SessionError::PromptNotHeld`), so a press on a card the prompt marks
/// sends nothing.
#[test]
fn a_card_press_sends_no_click_to_a_prompt_the_session_does_not_hold() {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let target = builder
        .card(ZoneName::Battlefield, Side::OPPONENT, "Snapcaster Mage")
        .slot;
    let mut unheld = prompt(
        Purpose::Target,
        "Choose a target.",
        Vec::new(),
        ShapeBody::Candidates,
    );
    unheld.marks = vec![Marked {
        on: Subject::Object { slot: target },
        mark: Mark::Eligible,
    }];
    let update = deciding_view(&builder, unheld);

    let mut pointer = page_from(&update);
    pointer.press(&format!("card #{target}"));
    assert_eq!(pointer.take_commands(), Vec::new());
}

#[test]
fn choosing_a_target_sends_the_same_command_as_clicking_it() {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let target = builder
        .card(ZoneName::Battlefield, Side::OPPONENT, "Snapcaster Mage")
        .slot;
    let mut choose_target = prompt(
        Purpose::Target,
        "Choose a target.",
        vec![button(ButtonId::Cancel, "Cancel", false, true)],
        testing::one_pick(),
    );
    choose_target.marks = vec![Marked {
        on: Subject::Object { slot: target },
        mark: Mark::Eligible,
    }];
    let update = deciding_view(&builder, choose_target);

    let mut pointer = page_from(&update);
    pointer.press(&format!("card #{target}"));
    let expected = pointer.take_commands();
    assert_eq!(expected.len(), 1);

    let mut nav = page_from(&update);
    nav.nav(Nav::Group(4));
    for _ in 0..10 {
        if nav.focus().0.is_some_and(|f| f.id.0 == u32::from(target.0)) {
            break;
        }
        nav.nav(Nav::Right);
    }
    assert_eq!(nav.focus().0.map(|f| f.id.0), Some(u32::from(target.0)));
    nav.nav(Nav::Confirm);
    assert_eq!(nav.take_commands(), expected);
}

#[test]
fn arranging_cards_on_top_or_bottom_of_a_library_sends_the_same_command_as_dragging() {
    let stories = app_client::stories::embedded();
    let source = stories
        .iter()
        .find(|source| source.name == "story/game_table/halimar-depths-ipad")
        .expect("the Halimar Depths capture");
    let story = Story::parse(&source.text).expect("capture parses");
    let Body::Capture { capture, .. } = story.body else {
        panic!("the story is a capture");
    };
    let mut messages = capture.messages;
    messages.push(FixtureMessage::response("click", &ClickReply::Answered));
    let make = || {
        let mut page = Page::new(
            crate::test_data::data(),
            Recording(messages.clone()).into(),
            Side::YOU,
            story.header.window,
        )
        .expect("page opens");
        page.still();
        page.take_commands();
        page
    };

    let mut pointer = make();
    let start_rect = pointer.find("card #274").rect();
    let end_rect = pointer.find("card #48").rect();
    pointer.drag_between(
        Vec2::new(
            start_rect.x + start_rect.width / 2.0,
            start_rect.y + start_rect.height / 2.0,
        ),
        Vec2::new(
            end_rect.x + end_rect.width / 2.0,
            end_rect.y + end_rect.height / 2.0,
        ),
    );
    let expected = pointer.take_commands();
    assert_eq!(expected.len(), 1);

    let mut nav = make();
    let first_id = {
        let el = nav.find("card #274");
        nav.frame().resolved[el.index as usize].id
    };
    nav.nav(Nav::Group(6));
    let at_group = nav.focus();
    for dir in [
        Nav::Right,
        Nav::Left,
        Nav::Left,
        Nav::Left,
        Nav::Right,
        Nav::Right,
    ] {
        if nav.focus().0.is_some_and(|f| f.id == first_id) && nav.focus().1 {
            break;
        }
        nav.nav(dir);
    }
    assert_eq!(
        nav.focus().0.map(|f| f.id),
        Some(first_id),
        "at_group={at_group:?}, final={:?}",
        nav.focus()
    );
    nav.nav(Nav::Confirm);
    nav.nav(Nav::Right);
    nav.nav(Nav::Confirm);
    assert_eq!(nav.take_commands(), expected);
}

fn focus_card_by_nav(page: &mut Page, slot: vellum_protocol::protocol::ObjectId) {
    let el = page.find(&format!("card #{slot}"));
    let id = page.frame().resolved[el.index as usize].id;
    let targets = page.focus_targets();
    let group = targets
        .iter()
        .find(|t| t.id == id)
        .unwrap_or_else(|| panic!("card #{slot} ({id:?}) not in targets"))
        .group;
    for _ in 0..8 {
        if page.focus().0.is_some_and(|f| f.group == Some(group)) && page.focus().1 {
            break;
        }
        page.nav(Nav::NextGroup);
    }
    for dir in [
        Nav::Right,
        Nav::Left,
        Nav::Up,
        Nav::Down,
        Nav::Right,
        Nav::Left,
    ] {
        if page.focus().0.is_some_and(|f| f.id == id) && page.focus().1 {
            break;
        }
        page.nav(dir);
    }
    assert_eq!(page.focus().0.map(|f| f.id), Some(id));
}

#[test]
fn choosing_several_cards_in_a_chooser_sends_the_same_commands_as_clicking() {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let first = builder
        .card(ZoneName::Graveyard, Side::YOU, "Brainstorm")
        .slot;
    let second = builder.card(ZoneName::Graveyard, Side::YOU, "Ponder").slot;
    let mut pick = prompt(
        Purpose::Move,
        "Choose two cards.",
        vec![button(ButtonId::Confirm, "Submit 0", true, false)],
        ShapeBody::Pick {
            tray: vec![first, second],
            least: 2,
            most: 2,
            picked: Vec::new(),
            warned: Vec::new(),
            blocked: Vec::new(),
        },
    );
    pick.marks = vec![
        Marked {
            on: Subject::Object { slot: first },
            mark: Mark::Eligible,
        },
        Marked {
            on: Subject::Object { slot: second },
            mark: Mark::Eligible,
        },
    ];
    let mut after_first = pick.clone();
    after_first.revision = 3;
    after_first.body = ShapeBody::Pick {
        tray: vec![first, second],
        least: 2,
        most: 2,
        picked: vec![Subject::Object { slot: first }],
        warned: Vec::new(),
        blocked: Vec::new(),
    };
    let update = deciding_view(&builder, pick);
    let make = || {
        let recording = Recording(vec![
            FixtureMessage::game_update(&update),
            FixtureMessage::response(
                "click",
                &ClickReply::Open {
                    prompt: Box::new(after_first.clone()),
                },
            ),
            FixtureMessage::response("click", &ClickReply::Answered),
        ]);
        let mut page = Page::new(crate::test_data::data(), recording.into(), Side::YOU, SIZE)
            .expect("page opens");
        page.still();
        page.take_commands();
        page
    };

    let mut pointer = make();
    pointer.press(&format!("card #{first}"));
    pointer.press(&format!("card #{second}"));
    let expected = pointer.take_commands();
    assert_eq!(expected.len(), 2);

    let mut nav = make();
    focus_card_by_nav(&mut nav, first);
    nav.nav(Nav::Confirm);
    focus_card_by_nav(&mut nav, second);
    nav.nav(Nav::Confirm);
    assert_eq!(nav.take_commands(), expected);
}

#[test]
fn setting_a_slider_with_nav_saves_settings_as_dragging_does() {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let update = deciding_view(
        &builder,
        prompt(
            Purpose::Priority,
            "",
            vec![button(ButtonId::Decline, "Pass", true, true)],
            ShapeBody::Candidates,
        ),
    );
    let open_audio = |page: &mut Page| {
        page.client_mut()
            .dispatch(&Action::new(SettingsMessage::Open));
        page.step(Duration::from_millis(600));
        page.press("button \"Audio\"");
        page.step(Duration::from_millis(400));
        while page.next_request().is_some() {}
    };

    let mut pointer = page_from(&update);
    open_audio(&mut pointer);
    let slider = pointer.find("slider \"Music\"").rect();
    pointer.drag_between(
        Vec2::new(
            slider.x + slider.width / 2.0,
            slider.y + slider.height / 2.0,
        ),
        Vec2::new(
            slider.x + slider.width * 0.55,
            slider.y + slider.height / 2.0,
        ),
    );
    let pointer_saved = std::iter::from_fn(|| pointer.next_request())
        .any(|r| matches!(r, Request::SaveSettings(_)));
    assert!(pointer_saved, "dragging the slider saves settings");

    let mut nav = page_from(&update);
    open_audio(&mut nav);
    nav.press("slider \"Music\"");
    while nav.next_request().is_some() {}
    nav.nav(Nav::Right);
    let nav_saved =
        std::iter::from_fn(|| nav.next_request()).any(|r| matches!(r, Request::SaveSettings(_)));
    assert!(nav_saved, "Nav::Right on focused slider saves settings");
}

#[test]
fn scrolling_a_long_list_and_picking_sends_the_same_command_as_wheel_and_click() {
    let story = Story::parse(include_str!(
        "../../../game_table/stories/predict-catalog-scroll.story"
    ))
    .expect("the Predict capture parses");
    let Body::Capture { capture, .. } = story.body else {
        panic!("the Predict story is a capture");
    };
    let mut messages = capture.messages;
    messages.push(FixtureMessage::response("click", &ClickReply::Answered));

    let make = || {
        let mut page = Page::new(
            crate::test_data::data(),
            Recording(messages.clone()).into(),
            Side::YOU,
            story.header.window,
        )
        .expect("page opens");
        page.still();
        page.take_commands();
        page
    };

    let mut pointer = make();
    pointer.wheel(Vec2::new(876.0, 392.0), Vec2::new(0.0, -160.0));
    pointer.press("button \"Chart a Course\"");
    let expected = pointer.take_commands();
    assert_eq!(expected.len(), 1);

    let mut nav = make();
    // Opening the catalog puts the text cursor in its search field but leaves navigation
    // focus on the table, so start where a player's first navigation press into the prompt
    // lands: on the list's first row.
    let list = nav.find("list \"entries\"").index as usize;
    let first = nav
        .frame()
        .resolved
        .iter()
        .find(|e| e.parent as usize == list && e.role == Role::Button)
        .expect("the list has rows")
        .id;
    nav.client_mut().set_focus(first, FramePlace::Layer);
    nav.nav(Nav::ScrollDown);
    for _ in 0..30 {
        let row = nav.try_find("button \"Chart a Course\"");
        if row.is_ok_and(|el| el.interactive) {
            break;
        }
        nav.nav(Nav::Down);
    }
    let target = nav.find("button \"Chart a Course\"");
    assert!(target.interactive, "Chart a Course became interactive");
    let target_id = nav.frame().resolved[target.index as usize].id;
    // Move focus to Chart a Course if not already there, then Confirm.
    for _ in 0..30 {
        if nav.focus().0.is_some_and(|f| f.id == target_id) {
            break;
        }
        nav.nav(Nav::Down);
    }
    assert_eq!(nav.focus().0.map(|f| f.id), Some(target_id));
    nav.nav(Nav::Confirm);
    assert_eq!(nav.take_commands(), expected);
}
