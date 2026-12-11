//! The choice prompts (`prompts::choose`): a yes or no holds the card it is about up in the
//! tray and answers with its buttons, a number steps through the values it offers, and the
//! choice among a card's ways draws the card once a way over the table.

use crate::reference;
use app_client::Input;
use app_client::command::{Reply, SessionCommand, SessionError};
use app_client::{Client, Config};
use app_screens::screens::settings::{Message as SettingsMessage, Tab};
use glam::Vec2;
use kit_frame::frame::{Frame, Role, StateBits};
use kit_ui::element::Action;
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{Insets, Key, KeyCode, KeyPhase, Modifiers, PointerPhase, Size};
use vellum_card_records::{TokenMakers, card_records_among};
use vellum_messages::Msg;
use vellum_protocol::GameUpdate;
use vellum_protocol::ipc::ChooseRequest;
use vellum_protocol::prompt::{
    ButtonId, Click, ClickRequest, CostSymbol, Phyrexian, PromptButton, PromptView, Purpose,
    ShapeBody,
};
use vellum_protocol::protocol::{
    Candidate, CandidateIndex, CandidateView, DecisionView, Kind, ObjectId, PassTo, SessionId,
    Side, Status, Step, ZoneName,
};
use vellum_protocol::testing::{self, ScriptBuilder, ViewBuilder};

use super::flat_layer::{centre, client, decision, edges, find, pointer};

/// A millisecond, in the nanoseconds `Client::frame` takes.
const MS: u64 = 1_000_000;

/// The window `flat_layer::client` and the ways test draw.
const SIZE: Size = Size {
    width: 1440.0,
    height: 900.0,
};

fn button(id: ButtonId, label: &str, primary: bool, enabled: bool) -> PromptButton {
    PromptButton {
        id,
        label: Msg::literal(label),
        caption: Msg::default(),
        enabled,
        primary,
        kind: vellum_protocol::prompt::ButtonKind::Other,
    }
}

pub(super) fn prompt(
    purpose: Purpose,
    title: &str,
    buttons: Vec<PromptButton>,
    body: ShapeBody,
) -> PromptView {
    let mut prompt = testing::prompt(purpose, title, buttons, body);
    prompt.revision = 2;
    prompt
}

/// `builder`'s view, with the viewer deciding `prompt` among `candidates`.
pub(super) fn deciding(
    builder: &ViewBuilder,
    prompt: PromptView,
    candidates: Vec<CandidateView>,
) -> Input {
    let mut view = builder.build();
    view.status = Status::Deciding {
        decision: DecisionView {
            id: decision(),
            kind: Kind::Priority,
            candidates,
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
    Input::Update(Box::new(GameUpdate {
        session: SessionId(1),
        view,
    }))
}

/// Presses the element at `index` of `frame` and returns the click it queued, if any.
fn press(client: &mut Client, at: Vec2) -> Option<Click> {
    client.handle(pointer(PointerPhase::Down, at));
    client.handle(pointer(PointerPhase::Up, at));
    match client.next_command() {
        Some(SessionCommand::Click(ClickRequest { click, .. })) => Some(click),
        None => None,
        Some(other) => panic!("a press queues a click, not {other:?}"),
    }
}

/// The centre of the card in `slot` as `frame` draws it.
fn card_centre(frame: &Frame, slot: ObjectId) -> Vec2 {
    let index = (frame.resolved.iter())
        .position(|element| element.role == Role::Card && element.id.0 == u32::from(slot.0))
        .expect("the card is drawn");
    centre(frame, index)
}

fn priority_button(label: &str, caption: &str, enabled: bool) -> Input {
    let mut board = ViewBuilder::new();
    board.script(ScriptBuilder::reset().build());
    let pass_to = if label == "Resolve" {
        board.card(ZoneName::Stack, Side::OPPONENT, "Lightning Bolt");
        PassTo::Resolve
    } else {
        PassTo::Step {
            step: Step::PostcombatMain,
        }
    };
    let mut primary = button(ButtonId::Decline, label, true, enabled);
    primary.caption = Msg::literal(caption);
    let prompt = prompt(Purpose::Priority, "", vec![primary], testing::one_pick());
    let Input::Update(mut update) = deciding(&board, prompt, Vec::new()) else {
        unreachable!("deciding is a view update");
    };
    update.view.turn.number = 4;
    update.view.turn.step = Step::PrecombatMain;
    let Status::Deciding { decision } = &mut update.view.status else {
        unreachable!("the view has a decision");
    };
    decision.pass_to = Some(pass_to);
    Input::Update(update)
}

fn key(client: &mut Client, code: KeyCode, phase: KeyPhase) {
    client.handle(Input::Device(DeviceInput::Key(Key {
        code,
        phase,
        modifiers: Modifiers::default(),
    })));
}

#[test]
fn space_and_enter_press_the_primary_priority_button_once() {
    for (label, caption) in [("Next", "To Main 2"), ("Resolve", "")] {
        for code in [KeyCode::Space, KeyCode::Enter] {
            let mut client = client();
            client.handle(priority_button(label, caption, true));
            find(client.frame(0), Role::Button, label);
            key(&mut client, code, KeyPhase::Down);
            assert_eq!(
                client.next_command(),
                Some(SessionCommand::Click(ClickRequest {
                    decision: decision(),
                    revision: 2,
                    click: Click::Button {
                        button: ButtonId::Decline
                    },
                })),
                "{code:?} presses {label}"
            );
            for phase in [KeyPhase::Repeat, KeyPhase::Up, KeyPhase::Down] {
                key(&mut client, code, phase);
                assert_eq!(
                    client.next_command(),
                    None,
                    "{phase:?} while awaiting a reply"
                );
            }
        }
    }
}

#[test]
fn priority_button_shortcuts_require_an_enabled_button() {
    let mut client = client();
    client.handle(priority_button("Next", "To Main 2", false));
    find(client.frame(0), Role::Button, "Next");
    for code in [KeyCode::Space, KeyCode::Enter] {
        key(&mut client, code, KeyPhase::Down);
        assert_eq!(client.next_command(), None);
    }
}

#[test]
fn priority_button_shortcuts_leave_the_game_alone_while_settings_are_open() {
    let mut client = client();
    client.handle(priority_button("Next", "To Main 2", true));
    find(client.frame(0), Role::Button, "Next");
    client.dispatch(&Action::new(SettingsMessage::Open));
    client.dispatch(&Action::new(SettingsMessage::Tab(Tab::Audio)));
    find(client.frame(MS), Role::Slider, "Music");
    for code in [KeyCode::Space, KeyCode::Enter] {
        key(&mut client, code, KeyPhase::Down);
        assert_eq!(client.next_command(), None);
    }
}

/// Return presses the focused control, and Space the orange button whatever is focused, so
/// that Space passes priority as it does in Arena.
#[test]
fn priority_button_shortcuts_press_the_focused_control() {
    for (code, pressed) in [
        (KeyCode::Space, ButtonId::Decline),
        (KeyCode::Enter, ButtonId::PassOn),
    ] {
        let mut client = client();
        let input = prompt(
            Purpose::Priority,
            "",
            vec![
                button(ButtonId::Decline, "Next", true, true),
                button(ButtonId::PassOn, "To End Turn", false, true),
            ],
            testing::one_pick(),
        );
        client.handle(deciding(&ViewBuilder::new(), input, Vec::new()));
        client.frame(0);
        let frame = client.frame(MS);
        let pass_on = frame.resolved[find(frame, Role::Button, "To End Turn")];
        client.set_focus(pass_on.id, pass_on.place);
        client.show_focus();
        let frame = client.frame(2 * MS);
        assert!(
            frame.resolved[find(frame, Role::Button, "To End Turn")]
                .state
                .has(StateBits::FOCUSED)
        );
        key(&mut client, code, KeyPhase::Down);
        assert_eq!(
            client.next_command(),
            Some(SessionCommand::Click(ClickRequest {
                decision: decision(),
                revision: 2,
                click: Click::Button { button: pressed },
            })),
            "{code:?} presses {pressed:?}"
        );
    }
}

#[test]
fn a_return_cost_cancel_button_takes_back_the_cast() {
    let mut client = client();
    let question = prompt(
        Purpose::ReturnToHandCost,
        "Return an Island you control to its owner's hand.",
        vec![
            button(ButtonId::Cancel, "Cancel", false, true),
            button(ButtonId::Confirm, "Submit 0", false, false),
        ],
        ShapeBody::Pick {
            tray: Vec::new(),
            least: 1,
            most: 1,
            picked: Vec::new(),
            warned: Vec::new(),
            blocked: Vec::new(),
        },
    );
    client.handle(deciding(&ViewBuilder::new(), question, Vec::new()));
    let frame = client.frame(0);
    let cancel = centre(frame, find(frame, Role::Button, "Cancel"));
    for phase in [
        PointerPhase::Down,
        PointerPhase::Up,
        PointerPhase::Down,
        PointerPhase::Up,
    ] {
        client.handle(pointer(phase, cancel));
    }
    assert_eq!(
        client.next_command(),
        Some(SessionCommand::Cancel(decision()))
    );
    assert_eq!(client.next_command(), None);

    client.handle(Input::Reply(Reply::DecisionAction {
        decision: decision(),
        result: Err(SessionError::NotCancellable),
    }));
    client.handle(pointer(PointerPhase::Down, cancel));
    client.handle(pointer(PointerPhase::Up, cancel));
    assert_eq!(
        client.next_command(),
        Some(SessionCommand::Cancel(decision()))
    );
}

#[test]
fn pass_on_is_submitted_once_while_waiting_for_its_reply() {
    let mut client = client();
    let mut priority = prompt(
        Purpose::Priority,
        "",
        vec![
            button(ButtonId::Decline, "Next", true, true),
            button(ButtonId::PassOn, "To End Turn", false, true),
        ],
        testing::one_pick(),
    );
    let builder = ViewBuilder::new();
    client.handle(deciding(&builder, priority.clone(), Vec::new()));
    let frame = client.frame(0);
    let pass_on = centre(frame, find(frame, Role::Button, "To End Turn"));
    let click = Click::Button {
        button: ButtonId::PassOn,
    };
    assert_eq!(press(&mut client, pass_on), Some(click));
    assert_eq!(press(&mut client, pass_on), None);

    priority.revision += 1;
    client.handle(deciding(&builder, priority, Vec::new()));
    client.frame(MS);
    assert_eq!(press(&mut client, pass_on), None);
}

#[test]
fn a_yes_or_no_holds_its_card_up_and_its_yes_sends_the_first_option() {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let card = builder
        .card(ZoneName::Graveyard, Side::YOU, "Brainstorm")
        .slot;
    let question = prompt(
        Purpose::Move,
        "Return Brainstorm to your hand?",
        vec![
            button(ButtonId::Option { index: 0 }, "Yes", true, true),
            button(ButtonId::Option { index: 1 }, "No", false, true),
        ],
        ShapeBody::YesNo {
            about: vec![card],
            places: None,
        },
    );
    let mut client = client();
    client.handle(Input::Update(Box::new(builder.update())));
    client.frame(0);
    client.handle(deciding(&builder, question, Vec::new()));
    client.frame(MS);
    client.frame(5_000 * MS);
    let frame = client.frame(10_000 * MS);
    let (tray, _) = reference().tray.on_window(SIZE);
    let held = card_centre(frame, card);
    assert!(
        (tray.x..tray.x + tray.width).contains(&held.x)
            && (tray.y..tray.y + tray.height).contains(&held.y),
        "the card stands in the tray {tray:?}, not at {held}"
    );
    let yes = centre(frame, find(frame, Role::Button, "Yes"));
    assert_eq!(
        press(&mut client, yes),
        Some(Click::Button {
            button: ButtonId::Option { index: 0 }
        })
    );
}

#[test]
fn a_table_yes_or_no_centers_its_question_in_the_heading_with_buttons_in_the_dock() {
    // Generic layout checks catch overlap and off-screen placement, not whether a question sits
    // in the centered table heading instead of over the right-hand dock.
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let question = prompt(
        Purpose::MayShuffle,
        "Shuffle?",
        vec![
            button(ButtonId::Option { index: 0 }, "Take Action", true, true),
            button(ButtonId::Option { index: 1 }, "Decline", false, true),
        ],
        ShapeBody::YesNo {
            about: Vec::new(),
            places: None,
        },
    );
    let mut client = client();
    client.handle(Input::Update(Box::new(builder.update())));
    client.frame(0);
    client.handle(deciding(&builder, question, Vec::new()));
    let frame = client.frame(MS);
    let heading = find(frame, Role::Region, "prompt heading");
    let heading_centre = centre(frame, heading);
    assert!(
        (heading_centre.x - SIZE.width / 2.0).abs() < 2.0,
        "table yes/no heading should be horizontally centered at {}, got {heading_centre}",
        SIZE.width / 2.0
    );
    let asks = centre(frame, find(frame, Role::Text, "Shuffle?"));
    assert!(
        (asks.x - SIZE.width / 2.0).abs() < 2.0,
        "table yes/no question text should be horizontally centered, got {asks}"
    );
    let take_action = centre(frame, find(frame, Role::Button, "Take Action"));
    let decline = centre(frame, find(frame, Role::Button, "Decline"));
    assert!(
        take_action.x > SIZE.width * 0.75 && decline.x > SIZE.width * 0.75,
        "buttons should remain in the right-hand dock: take_action={take_action}, decline={decline}"
    );
    assert!(
        decline.y < take_action.y,
        "Decline should stand above Take Action: decline={decline}, take_action={take_action}"
    );
}

/// Arena's X prompt (`0VsYGs88NXA 55:32.5`) draws "Pay" over "X = 2" inside the button between
/// the steps, and neither the value nor the cost it makes anywhere else.
#[test]
fn the_value_of_x_is_on_its_pay_button_between_the_steps() {
    // Replicate and multikicker counts are paid on the same button, in the same place.
    for purpose in [Purpose::X, Purpose::Replicate, Purpose::Multikicker] {
        pays_between_the_steps(purpose);
    }
}

fn pays_between_the_steps(purpose: Purpose) {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let mut pay = button(ButtonId::Confirm, "Pay", true, true);
    pay.caption = Msg::literal("X = 2");
    let number = prompt(
        purpose,
        "Select a value for X.",
        vec![pay, button(ButtonId::Cancel, "Cancel", false, true)],
        ShapeBody::Number {
            range_max: None,
            values: vec![0, 1, 2, 4, 7],
            value: 2,
            detail: Some(Msg::literal("{2}{U}")),
            symbols: Vec::new(),
        },
    );
    let mut client = client();
    client.handle(deciding(&builder, number, Vec::new()));
    let frame = client.frame(0);
    let named = |role: Role, name: &str| {
        (frame.resolved.iter())
            .any(|element| element.role == role && frame.name(element.name) == name)
    };
    assert!(!named(Role::Text, "{2}{U}"), "Arena shows no cost for X");
    assert!(!named(Role::Text, "2"), "Arena shows X only on its button");
    let (left, top, right, bottom) = edges(frame, find(frame, Role::Button, "Pay"));
    for line in ["Pay", "X = 2"] {
        let at = centre(frame, find(frame, Role::Text, line));
        assert!(
            (left..right).contains(&at.x) && (top..bottom).contains(&at.y),
            "{line:?} is drawn inside the Pay button"
        );
    }
    let more = centre(frame, find(frame, Role::Button, "More"));
    let less = centre(frame, find(frame, Role::Button, "Less"));
    let up_five = centre(frame, find(frame, Role::Button, "+5"));
    let pay = centre(frame, find(frame, Role::Button, "Pay"));
    find(frame, Role::Button, "-5");
    // A player asked for the question and its stepper together by Cancel, not apart from it
    // under the spell: the question stands over the steps, and the steps just over Cancel.
    let (_, cancel_top, _, _) = edges(frame, find(frame, Role::Button, "Cancel"));
    let (_, _, _, asks_bottom) = edges(frame, find(frame, Role::Text, "Select a value for X."));
    assert!(asks_bottom <= top, "the question stands over the steps");
    assert!(
        bottom <= cancel_top && cancel_top - bottom < 40.0,
        "the steps stand just over Cancel ({bottom} over {cancel_top})"
    );
    assert_eq!(
        press(&mut client, more),
        Some(Click::Number { n: 4, on: None })
    );
    assert_eq!(
        press(&mut client, less),
        Some(Click::Number { n: 1, on: None })
    );
    assert_eq!(
        press(&mut client, up_five),
        Some(Click::Number { n: 7, on: None })
    );
    assert_eq!(
        press(&mut client, pay),
        Some(Click::Button {
            button: ButtonId::Confirm
        })
    );
}

#[test]
fn a_number_at_its_highest_value_cannot_step_up() {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let number = prompt(
        Purpose::X,
        "Choose X.",
        vec![button(ButtonId::Confirm, "Done", true, true)],
        ShapeBody::Number {
            range_max: None,
            values: vec![0, 1],
            value: 1,
            detail: None,
            symbols: Vec::new(),
        },
    );
    let mut client = client();
    client.handle(deciding(&builder, number, Vec::new()));
    let frame = client.frame(0);
    let more = find(frame, Role::Button, "More");
    assert!(frame.resolved[more].state.has(StateBits::DISABLED));
    let at = centre(frame, more);
    assert_eq!(press(&mut client, at), None);
}

#[test]
fn a_counter_payment_steps_above_the_candidate_index_limit() {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let number = prompt(
        Purpose::PayAnyCounters,
        "Choose amount of {E} to pay.",
        vec![button(ButtonId::Confirm, "Pay 65536", true, true)],
        ShapeBody::Number {
            range_max: Some(70_003),
            values: Vec::new(),
            value: 65_536,
            detail: None,
            symbols: Vec::new(),
        },
    );
    let mut client = client();
    client.handle(deciding(&builder, number, Vec::new()));
    let frame = client.frame(0);
    let more = centre(frame, find(frame, Role::Button, "More"));
    assert_eq!(
        press(&mut client, more),
        Some(Click::Number {
            n: 65_537,
            on: None
        })
    );
}

/// "Select Cost" draws each Phyrexian symbol of the cost as a button: a press on one sends
/// its index in the cost, and one the player cannot switch is disabled and sends nothing.
#[test]
fn a_phyrexian_symbol_is_a_button_that_sends_its_place_in_the_cost() {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let symbol = |symbol: &str, phyrexian: Option<(bool, bool)>| CostSymbol {
        symbol: symbol.to_owned(),
        phyrexian: phyrexian.map(|(life, enabled)| Phyrexian { life, enabled }),
    };
    let cost = prompt(
        Purpose::PhyrexianCost,
        "Select Cost",
        vec![button(ButtonId::Confirm, "Done", true, true)],
        ShapeBody::Number {
            range_max: None,
            values: vec![0, 1],
            value: 1,
            detail: None,
            symbols: vec![
                symbol("{1}", None),
                symbol("{B/P}", Some((true, true))),
                symbol("{B/P}", Some((false, false))),
            ],
        },
    );
    let mut client = client();
    client.handle(deciding(&builder, cost, Vec::new()));
    let frame = client.frame(0);
    find(frame, Role::Text, "{1}");
    let first = find(frame, Role::Button, "Phyrexian symbol 1");
    let second = find(frame, Role::Button, "Phyrexian symbol 2");
    assert!(frame.resolved[second].state.has(StateBits::DISABLED));
    let (first, second) = (centre(frame, first), centre(frame, second));
    assert_eq!(press(&mut client, first), Some(Click::Entry { index: 1 }));
    assert_eq!(press(&mut client, second), None);
}

#[test]
fn the_ways_to_use_a_card_draw_one_face_each_and_a_disabled_way_sends_nothing() {
    const NAME: &str = "Teferi, Time Raveler";
    const LONG: &str = "Teferi, Time Raveler: Use an ability with a caption that wraps.";
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let teferi = builder.card(ZoneName::Battlefield, Side::YOU, NAME).slot;
    let mut ways = prompt(
        Purpose::Act,
        "Choose One",
        vec![
            button(ButtonId::Option { index: 0 }, LONG, false, true),
            button(ButtonId::Ability { nth: 1 }, "−3", false, false),
            button(ButtonId::Decline, "Cancel", false, true),
        ],
        ShapeBody::Mode {
            about: vec![teferi],
            selection: None,
            displays: Vec::new(),
        },
    );
    ways.subtitle = Msg::literal("Click an option below to select it.");
    let candidates = vec![CandidateView {
        label: Msg::literal("+1"),
        option: Candidate::Activate {
            slot: teferi,
            ability: 1,
            granted: false,
            merged: None,
        },
        payments: Vec::new(),
        blocks: Vec::new(),
        nth: Some(0),
        text: None,
        targets: Vec::new(),
    }];
    let view = builder.build();
    let names = view.objects.iter().filter_map(|o| o.name.as_deref());
    let mut client = Client::new(crate::test_data::data(), Config::LARGEST);
    client.handle(Input::Device(DeviceInput::Surface {
        size: SIZE,
        scale: 2.0,
        safe_area: Insets::default(),
    }));
    client.handle(Input::Cards(Box::new(card_records_among(
        names,
        TokenMakers::NONE,
    ))));
    client.handle(deciding(&builder, ways, candidates));
    let frame = client.frame(0);
    let faces: Vec<_> = (frame.resolved.iter())
        .filter(|element| element.role == Role::Region && frame.name(element.name) == "face")
        .map(|element| element.corners)
        .collect();
    assert_eq!(faces.len(), 2, "one face for each way");
    let long = &frame.resolved[find(frame, Role::Text, LONG)];
    let short = &frame.resolved[find(frame, Role::Text, "−3")];
    assert!(long.corners[0].y - long.corners[3].y > short.corners[0].y - short.corners[3].y);
    assert!((faces[0][3].y - faces[1][3].y).abs() < 0.5);
    assert!((long.corners[3].y - short.corners[3].y).abs() < 0.5);
    let cancel = check_ways_geometry(frame, &faces);
    let disabled = centre(frame, find(frame, Role::Button, "−3"));
    let enabled = centre(frame, find(frame, Role::Button, LONG));
    client.handle(pointer(PointerPhase::Move, enabled));
    let hovered = client.frame(0);
    let first = &hovered.resolved[find(hovered, Role::Button, LONG)];
    assert!(first.state.has(StateBits::HOVERED));
    let disabled_way = &hovered.resolved[find(hovered, Role::Button, "−3")];
    assert!(!first.state.has(StateBits::PAINTED) && !disabled_way.state.has(StateBits::PAINTED));
    assert!(
        hovered
            .resolved
            .iter()
            .filter(|element| element.role == Role::Region && hovered.name(element.name) == "face")
            .map(|element| element.corners)
            .eq(faces)
    );
    assert_eq!(press(&mut client, disabled), None);
    assert_eq!(
        press(&mut client, cancel),
        Some(Click::Button {
            button: ButtonId::Decline
        })
    );
    assert_eq!(
        press(&mut client, enabled),
        Some(Click::Button {
            button: ButtonId::Option { index: 0 }
        })
    );
}

/// Overlap checks would also pass with the heading and Cancel in the action dock.
fn check_ways_geometry(frame: &Frame, faces: &[[Vec2; 4]]) -> Vec2 {
    let heading = centre(frame, find(frame, Role::Text, "Choose One"));
    let subtitle = centre(
        frame,
        find(frame, Role::Text, "Click an option below to select it."),
    );
    let cancel = centre(frame, find(frame, Role::Button, "Cancel"));
    assert!(heading.y < subtitle.y && subtitle.y < faces[0][3].y);
    assert!(faces[0][0].y < cancel.y);
    assert!((cancel.x - heading.x).abs() < 1.0);
    for (face, fraction) in faces.iter().zip([0.39, 0.61]) {
        let center = f32::midpoint(face[0].x, face[1].x);
        assert!((center / SIZE.width - fraction).abs() < 0.01);
    }
    assert_eq!(
        frame
            .resolved
            .iter()
            .filter(|element| element.role == Role::Button && frame.name(element.name) == "Cancel")
            .count(),
        1
    );
    cancel
}

/// A catalog of the five colors, with the entry `chosen`, if any.
fn colors(chosen: Option<u16>) -> PromptView {
    let entries = ["White", "Blue", "Black", "Red", "Green"];
    prompt(
        Purpose::Choose,
        "Choose a color.",
        vec![button(
            ButtonId::Confirm,
            "Submit 1",
            true,
            chosen.is_some(),
        )],
        ShapeBody::Catalog {
            entries: entries.map(Msg::literal).to_vec(),
            mana: None,
            chosen,
        },
    )
}

#[test]
fn a_catalog_lists_its_entries_in_order_and_lights_the_one_chosen() {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let mut client = client();
    client.handle(deciding(&builder, colors(None), Vec::new()));
    let frame = client.frame(0);
    let tops: Vec<f32> = ["White", "Blue", "Black", "Red", "Green"]
        .map(|name| frame.resolved[find(frame, Role::Button, name)].corners[0].y)
        .to_vec();
    assert!(
        tops.windows(2).all(|pair| pair[0] < pair[1]),
        "the entries stand top to bottom in the session's order: {tops:?}"
    );
    let black = centre(frame, find(frame, Role::Button, "Black"));
    assert_eq!(press(&mut client, black), Some(Click::Entry { index: 2 }));

    client.handle(deciding(&builder, colors(Some(2)), Vec::new()));
    let frame = client.frame(MS);
    let lit = |name| {
        let index = find(frame, Role::Button, name);
        frame.resolved[index].state.has(StateBits::SELECTED)
    };
    assert!(lit("Black"), "the reply lights the entry chosen");
    assert!(!lit("Blue"), "and no other");
    let blue = centre(frame, find(frame, Role::Button, "Blue"));
    assert_eq!(press(&mut client, blue), Some(Click::Entry { index: 1 }));
    client.handle(deciding(&builder, colors(Some(1)), Vec::new()));
    let frame = client.frame(2 * MS);
    assert!(
        frame.resolved[find(frame, Role::Button, "Blue")]
            .state
            .has(StateBits::SELECTED)
    );
    assert!(
        !frame.resolved[find(frame, Role::Button, "Black")]
            .state
            .has(StateBits::SELECTED)
    );
    let submit = centre(frame, find(frame, Role::Button, "Submit 1"));
    assert_eq!(
        press(&mut client, submit),
        Some(Click::Button {
            button: ButtonId::Confirm
        })
    );
}

#[test]
fn no_card_takes_a_press_under_a_catalogs_shade() {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let card = (builder.card(ZoneName::Battlefield, Side::YOU, "Island")).slot;
    let mut client = client();
    client.handle(deciding(&builder, colors(None), Vec::new()));
    // The table covers itself for a prompt only once it is open: from the frame after the
    // one in which it settles.
    client.frame(0);
    let frame = client.frame(MS);
    let index = (frame.resolved.iter())
        .position(|element| element.role == Role::Card && element.id.0 == u32::from(card.0))
        .expect("the card is drawn");
    assert!(
        !frame.resolved[index].interactive,
        "a card under the shade takes no press"
    );
}

fn card_names(chosen: Option<u16>) -> PromptView {
    let entries = [
        "Dandân",
        "Island",
        "Memory Lapse",
        "Magical Hack",
        "Brainstorm",
        "Predict",
        "Another card",
    ];
    prompt(
        Purpose::CardName,
        "Choose a card name.",
        vec![button(
            ButtonId::Confirm,
            if chosen.is_some() {
                "Submit 1"
            } else {
                "Submit 0"
            },
            chosen.is_some(),
            chosen.is_some(),
        )],
        ShapeBody::Catalog {
            entries: entries.map(Msg::literal).to_vec(),
            mana: None,
            chosen,
        },
    )
}

fn send_key(client: &mut Client, code: KeyCode) -> Option<Click> {
    client.handle(Input::Device(DeviceInput::Key(Key {
        code,
        phase: KeyPhase::Down,
        modifiers: Modifiers::default(),
    })));
    match client.next_command() {
        Some(SessionCommand::Click(ClickRequest { click, .. })) => Some(click),
        None => None,
        Some(other) => panic!("expected click or none, got {other:?}"),
    }
}

fn type_filter(client: &mut Client, words: &str) {
    client.handle(Input::Device(DeviceInput::Text(
        kit_ui::input::TextChange::Replace(words.to_owned()),
    )));
}

#[test]
fn card_name_of_kind_catalog_is_searchable() {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let mut client = client();
    let mut nonland = card_names(None);
    nonland.purpose = Purpose::CardNameOfKind;
    client.handle(deciding(&builder, nonland, Vec::new()));
    let frame = client.frame(0);
    let field = find(frame, Role::Field, "Filter...");
    assert!(
        frame.resolved[field].state.has(StateBits::FOCUSED),
        "the nonland card-name filter field takes focus on open"
    );
    type_filter(&mut client, "dandan");
    let frame = client.frame(MS);
    let visible: Vec<&str> = frame
        .resolved
        .iter()
        .filter(|el| el.role == Role::Button)
        .map(|el| frame.name(el.name))
        .filter(|name| {
            !matches!(
                *name,
                "Submit 0" | "Show log" | "Settings" | "Report bug" | "Undo" | "View Battlefield"
            )
        })
        .collect();
    assert_eq!(visible, vec!["Dandân"]);
}

#[test]
fn card_name_catalog_filters_navigates_picks_and_falls_back_to_another_card() {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let mut client = client();
    client.handle(deciding(&builder, card_names(None), Vec::new()));
    let frame = client.frame(0);
    // The search field appears and is focused when the card-name prompt opens.
    let field = find(frame, Role::Field, "Filter...");
    assert!(
        frame.resolved[field].state.has(StateBits::FOCUSED),
        "the card-name filter field takes focus on open"
    );

    // Accent-insensitive filtering matches Dandân when typing "dandan".
    type_filter(&mut client, "dandan");
    let frame = client.frame(MS);
    let visible: Vec<&str> = frame
        .resolved
        .iter()
        .filter(|el| el.role == Role::Button)
        .map(|el| frame.name(el.name))
        .filter(|name| {
            !matches!(
                *name,
                "Submit 0" | "Show log" | "Settings" | "Report bug" | "Undo" | "View Battlefield"
            )
        })
        .collect();
    assert_eq!(visible, vec!["Dandân"]);

    // Filtering "m" matches Memory Lapse (2) and Magical Hack (3) before Brainstorm (4);
    // ArrowDown moves highlight to Magical Hack and Return picks it.
    type_filter(&mut client, "m");
    client.frame(2 * MS);
    assert_eq!(send_key(&mut client, KeyCode::ArrowDown), None);
    assert_eq!(
        send_key(&mut client, KeyCode::Enter),
        Some(Click::Entry { index: 3 })
    );

    // Once Magical Hack is chosen by the session, pressing Return again confirms Submit 1.
    client.handle(Input::Reply(app_client::command::Reply::Click(Ok(
        vellum_protocol::prompt::ClickReply::Open {
            prompt: Box::new(card_names(Some(3))),
        },
    ))));
    client.frame(3 * MS);
    assert_eq!(
        send_key(&mut client, KeyCode::Enter),
        Some(Click::Button {
            button: ButtonId::Confirm
        })
    );

    // Clear the pending click reply, then type a card name not in the game: it falls back to
    // "Another card" (index 6).
    client.handle(Input::Reply(app_client::command::Reply::Click(Ok(
        vellum_protocol::prompt::ClickReply::Open {
            prompt: Box::new(card_names(None)),
        },
    ))));
    type_filter(&mut client, "Black Lotus");
    let frame = client.frame(4 * MS);
    let _ = find(frame, Role::Button, "Another card");
    assert_eq!(
        send_key(&mut client, KeyCode::Enter),
        Some(Click::Entry { index: 6 })
    );
}

#[test]
fn magical_hack_word_catalog_has_no_search_field() {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let mut client = client();
    let hack = prompt(
        Purpose::ReplaceWord,
        "Choose Word to Replace",
        vec![button(ButtonId::Confirm, "Submit 0", false, false)],
        ShapeBody::Catalog {
            entries: ["Plains", "Island", "Swamp", "Mountain", "Forest"]
                .map(Msg::literal)
                .to_vec(),
            mana: None,
            chosen: None,
        },
    );
    client.handle(deciding(&builder, hack, Vec::new()));
    let frame = client.frame(0);
    assert!(
        !frame.resolved.iter().any(|el| el.role == Role::Field),
        "short word catalogs like Magical Hack do not show a search field"
    );
    let _ = find(frame, Role::Button, "Island");
}

#[test]
fn a_crowded_tray_scrolls_to_its_last_card_and_clips_the_first_row() {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let tray: Vec<_> = (0..60)
        .map(|index| {
            builder
                .card(ZoneName::Graveyard, Side::YOU, &format!("Card {index}"))
                .slot
        })
        .collect();
    let first = u32::from(tray[0].0);
    let last = u32::from(tray[59].0);
    let choose = prompt(
        Purpose::Move,
        "Choose a card.",
        Vec::new(),
        ShapeBody::Pick {
            tray,
            least: 1,
            most: 1,
            picked: Vec::new(),
            warned: Vec::new(),
            blocked: Vec::new(),
        },
    );
    let mut client = client();
    client.handle(Input::Device(DeviceInput::Surface {
        size: Size {
            width: 375.0,
            height: 647.0,
        },
        scale: 2.0,
        safe_area: Insets::default(),
    }));
    client.handle(Input::Update(Box::new(builder.update())));
    client.frame(0);
    client.handle(deciding(&builder, choose, Vec::new()));
    client.frame(MS);
    client.frame(5_000 * MS);
    let frame = client.frame(10_000 * MS);
    let card = |frame: &Frame, id| {
        frame
            .resolved
            .iter()
            .copied()
            .find(|card| card.role == Role::Card && card.id.0 == id)
    };
    let first_card = card(frame, first).expect("the first row starts in view");
    assert!(
        card(frame, last).is_none(),
        "the last row starts below the viewport"
    );
    assert!((0..frame.resolved.len()).any(|at| frame.shown_by(at as u32) == Some(first_card.id)));
    let rect = kit_scene::hit::bounds(&first_card);
    let clip = first_card.clip.expect("the tray clips to its viewport");
    let roll = |distance: f32| {
        Input::Device(DeviceInput::Pointer(kit_ui::input::Pointer {
            id: 0,
            kind: kit_ui::input::PointerKind::Mouse,
            phase: PointerPhase::Wheel,
            position: Vec2::new(rect.x + rect.width / 2.0, clip.y + clip.height / 2.0),
            button: kit_ui::input::Button::None,
            wheel: Vec2::new(0.0, -distance),
            modifiers: kit_ui::input::Modifiers::default(),
        }))
    };
    client.handle(roll(rect.height / 4.0));
    let frame = client.frame(10_001 * MS);
    let clipped = card(frame, first).expect("part of the first row is still visible");
    let shown_box = (0..frame.resolved.len())
        .find(|&at| frame.shown_by(at as u32) == Some(clipped.id))
        .map(|at| &frame.resolved[at])
        .expect("the clipped card still has a shown box");
    let point = Vec2::new(rect.x + rect.width / 2.0, clip.y - 1.0);
    assert_eq!(clipped.clip, Some(clip));
    let clipped_bounds = kit_scene::hit::bounds(&clipped);
    assert!(clipped_bounds.y < point.y);
    assert_eq!(shown_box.clip, clipped.clip);
    assert_eq!(kit_scene::hit::bounds(shown_box), clipped_bounds);
    assert!(
        kit_scene::hit::hit(frame, point)
            .is_none_or(|at| frame.resolved[at as usize].id != clipped.id)
    );

    client.handle(roll(10_000.0));
    let frame = client.frame(10_002 * MS);
    assert!(card(frame, first).is_none());
    let reached = card(frame, last).expect("the last card scrolls into view");
    assert!(reached.interactive);
    let at = reached.corners.iter().copied().sum::<Vec2>() / 4.0;
    assert_eq!(
        kit_scene::hit::hit(frame, at).map(|index| frame.resolved[index as usize].id),
        Some(reached.id)
    );
}

#[test]
fn every_crowded_pick_and_put_back_card_keeps_a_press_target() {
    use kit_ui::input::PointerKind;
    use vellum_protocol::prompt::{Marked, Pile, PlaceName};
    use vellum_protocol::script::{Mark, Subject};

    for (size, kind) in [
        (SIZE, PointerKind::Mouse),
        (
            Size {
                width: 375.0,
                height: 647.0,
            },
            PointerKind::Touch,
        ),
    ] {
        for put_back in [false, true] {
            let mut builder = ViewBuilder::sample();
            builder.script(ScriptBuilder::reset().build());
            let dealt: Vec<_> = (0..if put_back { 128 } else { 64 })
                .map(|index| {
                    builder
                        .card(
                            if put_back {
                                ZoneName::Hand
                            } else {
                                ZoneName::Graveyard
                            },
                            Side::YOU,
                            &format!("Card {index}"),
                        )
                        .slot
                })
                .collect();
            // A picked card is in the first pile but still lies in dealt order in
            // the fan. A put-back has two independently scrolling drop areas.
            let (into, from) = dealt.split_at(if put_back { 64 } else { 1 });
            let ids = |cards: &[ObjectId]| {
                cards
                    .iter()
                    .map(|slot| u32::from(slot.0))
                    .collect::<Vec<_>>()
            };
            let body = ShapeBody::Split {
                piles: vec![
                    Pile {
                        label: Msg::literal(if put_back { "On top" } else { "Hand" }.to_owned()),
                        place: Some(if put_back {
                            PlaceName::OnTop
                        } else {
                            PlaceName::Hand
                        }),
                        cards: into.to_vec(),
                        exactly: Some(into.len() as u16),
                        closed: false,
                    },
                    Pile {
                        label: Msg::literal(if put_back { "Hand" } else { "Library" }.to_owned()),
                        place: (!put_back).then_some(PlaceName::Top),
                        cards: from.to_vec(),
                        exactly: None,
                        closed: false,
                    },
                ],
            };
            let mut chosen = prompt(Purpose::Move, "Choose cards.", Vec::new(), body);
            chosen.marks = dealt
                .iter()
                .map(|&slot| Marked {
                    on: Subject::Object { slot },
                    mark: Mark::Eligible,
                })
                .collect();
            let mut client = client();
            client.handle(Input::Device(DeviceInput::Surface {
                size,
                scale: 1.0,
                safe_area: Insets::default(),
            }));
            client.handle(Input::Update(Box::new(builder.update())));
            client.frame(0);
            client.handle(deciding(&builder, chosen, Vec::new()));
            client.frame(MS);
            client.frame(5_000 * MS);
            let mut now = 10_000 * MS;
            let side = client.table().profile().data().checks.target_points;
            let press_target = Size {
                width: side,
                height: side,
            };
            let groups = if put_back {
                vec![(ids(into), into[into.len() - 1]), (ids(from), from[0])]
            } else {
                vec![(ids(&dealt), from[0])]
            };

            for (group, first) in groups {
                assert_tray_press_targets(&mut client, &mut now, press_target, &group, first, kind);
            }
            if put_back {
                assert_scrolled_reorder(&mut client, now, press_target, into, kind);
            }
        }
    }
}

#[test]
/// A scry of many cards lies in one row that scrolls sideways (`TrayKind::Scry`): every card
/// can be scrolled to and pressed, and once the row is scrolled to its right end, a card let go
/// right of the top card's middle lands on the library's top.
fn a_crowded_scry_scrolls_its_row_and_lands_a_drag_at_its_scrolled_end() {
    use app_client::driver::Recording;
    use game_probe::story::{Body, Story};
    use kit_scene::hit::{bounds, free_rect};
    use kit_ui::input::PointerKind;
    use vellum_protocol::script::Subject;

    let catalog = app_client::stories::embedded();
    let story = catalog
        .iter()
        .find(|source| source.name == "story/game_hud/crowded-split")
        .expect("the crowded split story");
    let Body::Capture { capture, .. } = Story::parse(&story.text).unwrap().body else {
        panic!("the embedded table story is a capture");
    };
    let view = Recording(capture.messages).views().unwrap().pop().unwrap();
    let Status::Deciding { decision } = &view.view.status else {
        panic!("the story opens the split prompt");
    };
    let ShapeBody::Split { piles } = &decision.prompt.body else {
        panic!("the story has a scry's two piles");
    };

    for (size, kind) in [
        (SIZE, PointerKind::Mouse),
        (
            Size {
                width: 375.0,
                height: 647.0,
            },
            PointerKind::Touch,
        ),
    ] {
        let mut client = client();
        client.handle(Input::Device(DeviceInput::Surface {
            size,
            scale: 1.0,
            safe_area: Insets::default(),
        }));
        client.handle(Input::Update(Box::new(view.clone())));
        client.frame(0);
        client.frame(MS);
        client.frame(5_000 * MS);
        let mut now = 10_000 * MS;
        let side = client.table().profile().data().checks.target_points;
        let press_target = Size {
            width: side,
            height: side,
        };
        // The row opens at its left end, the bottom's deepest card first.
        let ids: Vec<_> = (piles.iter().flat_map(|pile| &pile.cards))
            .map(|slot| u32::from(slot.0))
            .collect();
        let leftmost = *piles[0].cards.last().unwrap();
        assert_tray_press_targets(&mut client, &mut now, press_target, &ids, leftmost, kind);

        // Scrolled to the right end: the second card on top, carried past the top card.
        let frame = client.frame(now);
        let source = piles[1].cards[1];
        let destination = piles[1].cards[0];
        let card = |slot: ObjectId| {
            frame
                .resolved
                .iter()
                .position(|item| item.role == Role::Card && item.id.0 == u32::from(slot.0))
                .expect("the last card is visible after scrolling")
        };
        let start = free_rect(frame, card(source) as u32, press_target)
            .expect("the row is scrolled to its right end");
        let end = bounds(&frame.resolved[card(destination)]);
        // A swipe along the row scrolls it, so the card is picked up by moving it upward first.
        let from = Vec2::new(start.x + start.width / 2.0, start.y + start.height / 2.0);
        let to = Vec2::new(end.x + end.width / 2.0 + 1.0, end.y + end.height / 2.0);
        for (phase, position) in [
            (PointerPhase::Down, from),
            (PointerPhase::Move, from - Vec2::new(2.0, 30.0)),
            (PointerPhase::Move, to),
            (PointerPhase::Up, to),
        ] {
            tray_pointer(&mut client, kind, phase, position);
        }
        client.frame(now + MS);
        assert_eq!(
            client.next_command(),
            Some(SessionCommand::Click(ClickRequest {
                decision: decision.id,
                revision: decision.prompt.revision,
                click: Click::Drop {
                    on: Subject::Object { slot: source },
                    pile: 1,
                    at: 0,
                },
            })),
            "{kind:?} drop on the library's top at the scrolled row's end"
        );
    }
}

fn assert_tray_press_targets(
    client: &mut Client,
    now: &mut u64,
    press_target: Size,
    group: &[u32],
    first: ObjectId,
    kind: kit_ui::input::PointerKind,
) {
    use kit_scene::hit::{Overlaps, has_free_rect, uncovered};

    let frame = client.frame(*now);
    let first = *frame
        .resolved
        .iter()
        .find(|item| item.role == Role::Card && item.id.0 == u32::from(first.0))
        .expect("the first card is shown");
    let grid = client
        .table()
        .tray_grid_index(usize::try_from(first.id.0).unwrap())
        .expect("the card belongs to a tray grid");
    let viewport = client
        .table()
        .tray_viewport(grid)
        .expect("the crowded group has a scrolling viewport");
    // A fan that stacks its ends cuts no card, so the wheel goes to the scrolling region's
    // middle.
    let region = client
        .table()
        .tray_clip_rect(grid)
        .expect("the tray scrolls");
    let at = Vec2::new(
        region.x + region.width / 2.0,
        region.y + region.height / 2.0,
    );
    let mut waiting: std::collections::BTreeSet<_> = group.iter().copied().collect();
    for step in 0..320 {
        let frame = client.frame(*now);
        let overlaps = Overlaps::new(frame);
        for (index, item) in frame.resolved.iter().enumerate() {
            if item.role == Role::Card
                && waiting.contains(&item.id.0)
                && has_free_rect(frame, &overlaps, index as u32, press_target)
            {
                waiting.remove(&item.id.0);
            }
        }
        if waiting.is_empty() {
            roll_tray(client, at, 100_000.0);
            *now += MS;
            return;
        }
        if step == 0 && kind == kit_ui::input::PointerKind::Touch {
            let rect = frame
                .resolved
                .iter()
                .enumerate()
                .filter(|(_, item)| item.role == Role::Card && group.contains(&item.id.0))
                .find_map(|(index, _)| uncovered(frame, index as u32))
                .expect("the tray shows a card to drag on");
            let start = Vec2::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
            let end = start - viewport.axes() * press_target.height;
            tray_pointer(client, kind, PointerPhase::Down, start);
            tray_pointer(client, kind, PointerPhase::Move, end);
            tray_pointer(client, kind, PointerPhase::Cancel, end);
            *now += MS;
            client.frame(*now);
            assert_ne!(
                client.table().tray_viewport(grid).unwrap().offset,
                viewport.offset,
                "a touch drag advances the tray along its scrolling axis"
            );
        } else {
            roll_tray(client, at, press_target.height);
        }
        *now += MS;
    }
    panic!("no full press square while scrolling for {waiting:?}");
}

fn roll_tray(client: &mut Client, at: Vec2, distance: f32) {
    let Input::Device(DeviceInput::Pointer(mut wheel)) = pointer(PointerPhase::Wheel, at) else {
        unreachable!("a pointer event");
    };
    wheel.wheel = Vec2::new(0.0, -distance);
    client.handle(Input::Device(DeviceInput::Pointer(wheel)));
    // Clear the synthetic mouse hover so a card under `at` does not rise over its right neighbour.
    client.handle(pointer(PointerPhase::Leave, at));
}

fn assert_scrolled_reorder(
    client: &mut Client,
    now: u64,
    press_target: Size,
    into: &[ObjectId],
    kind: kit_ui::input::PointerKind,
) {
    use kit_scene::hit::{bounds, free_rect};
    use vellum_protocol::script::Subject;

    let frame = client.frame(now);
    let card = |slot: ObjectId| {
        frame
            .resolved
            .iter()
            .position(|item| item.role == Role::Card && item.id.0 == u32::from(slot.0))
            .unwrap()
    };
    let source = free_rect(frame, card(into[0]) as u32, press_target)
        .expect("the top card has a press square after scrolling");
    let target = bounds(&frame.resolved[card(into[2])]);
    let start = Vec2::new(
        source.x + source.width / 2.0,
        source.y + source.height / 2.0,
    );
    let end = Vec2::new(
        target.x + target.width / 2.0,
        target.y + target.height / 2.0,
    );
    drag_tray_card(client, kind, start, end);
    client.frame(now + MS);
    let command = client.next_command();
    assert!(
        matches!(command, Some(SessionCommand::Click(ClickRequest {
        click: Click::Drop { on: Subject::Object { slot }, pile: 0, at: 3 },
        ..
    })) if slot == into[0]),
        "{kind:?} drop queued {command:?}"
    );
}

fn drag_tray_card(client: &mut Client, kind: kit_ui::input::PointerKind, start: Vec2, end: Vec2) {
    // A sideways touch picks up the card. A vertical swipe scrolls.
    for (phase, position) in [
        (PointerPhase::Down, start),
        (PointerPhase::Move, start + Vec2::new(30.0, 2.0)),
        (PointerPhase::Move, end),
        (PointerPhase::Up, end),
    ] {
        tray_pointer(client, kind, phase, position);
    }
}

fn tray_pointer(
    client: &mut Client,
    kind: kit_ui::input::PointerKind,
    phase: PointerPhase,
    position: Vec2,
) {
    let Input::Device(DeviceInput::Pointer(mut event)) = pointer(phase, position) else {
        unreachable!("a pointer event");
    };
    event.kind = kind;
    client.handle(Input::Device(DeviceInput::Pointer(event)));
}

/// The opening hand's dock hides the regular mulligan while a free mulligan is offered, and
/// tells the two apart by each button's kind: renamed labels change nothing.
#[test]
fn free_mulligan_hides_the_regular_mulligan_by_kind_not_words() {
    use vellum_protocol::prompt::ButtonKind;
    let mulligans = |labels: [&str; 3], free: bool| {
        let kinds = [
            ButtonKind::Other,
            ButtonKind::Mulligan,
            ButtonKind::FreeMulligan,
        ];
        let buttons = (0..if free { 3 } else { 2 })
            .map(|i| PromptButton {
                kind: kinds[i],
                ..button(
                    ButtonId::Option {
                        index: u16::try_from(i).unwrap(),
                    },
                    labels[i],
                    i == 0,
                    true,
                )
            })
            .collect();
        let view = prompt(
            Purpose::Mulligan,
            "Keep or mulligan?",
            buttons,
            ShapeBody::Mode {
                about: Vec::new(),
                selection: None,
                displays: Vec::new(),
            },
        );
        game_hud::prompts::bar_buttons(&view)
            .map(|button| button.id)
            .collect::<Vec<_>>()
    };
    let option = |index| ButtonId::Option { index };
    for labels in [
        ["Keep 7", "Mulligan", "Free Mulligan"],
        ["Garder", "Free Mulligan", "Mulligan gratuit"],
    ] {
        assert_eq!(
            mulligans(labels, true),
            [option(0), option(2)],
            "{labels:?}"
        );
        assert_eq!(
            mulligans(labels, false),
            [option(0), option(1)],
            "{labels:?}"
        );
    }
}

#[test]
fn duplicate_clicks_on_one_revision_are_dropped_while_distinct_picks_are_kept() {
    use vellum_protocol::prompt::{ClickReply, Marked};
    use vellum_protocol::script::{Mark, Subject};

    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let first = builder
        .card(ZoneName::Graveyard, Side::YOU, "Brainstorm")
        .slot;
    let second = builder.card(ZoneName::Graveyard, Side::YOU, "Ponder").slot;
    let mut choose = prompt(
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
    choose.marks = vec![
        Marked {
            on: Subject::Object { slot: first },
            mark: Mark::Eligible,
        },
        Marked {
            on: Subject::Object { slot: second },
            mark: Mark::Eligible,
        },
    ];
    let mut client = client();
    client.handle(Input::Update(Box::new(builder.update())));
    client.frame(0);
    client.handle(deciding(&builder, choose.clone(), Vec::new()));
    client.frame(MS);
    client.frame(5_000 * MS);
    let frame = client.frame(10_000 * MS);
    let first_at = card_centre(frame, first);
    let second_at = card_centre(frame, second);

    // Two identical clicks on the same decision and revision before a reply produce one command.
    for _ in 0..2 {
        client.handle(pointer(PointerPhase::Down, first_at));
        client.handle(pointer(PointerPhase::Up, first_at));
    }
    // A second pick on a different card before the reply has a different click value and is kept.
    client.handle(pointer(PointerPhase::Down, second_at));
    client.handle(pointer(PointerPhase::Up, second_at));
    let queued: Vec<_> = std::iter::from_fn(|| client.next_command()).collect();
    assert_eq!(
        queued,
        [
            SessionCommand::Click(ClickRequest {
                decision: decision(),
                revision: 2,
                click: Click::On {
                    on: Subject::Object { slot: first },
                },
            }),
            SessionCommand::Click(ClickRequest {
                decision: decision(),
                revision: 2,
                click: Click::On {
                    on: Subject::Object { slot: second },
                },
            }),
        ]
    );

    // Once a reply advances the revision, clicking the first card again is accepted.
    let mut next = choose;
    next.revision = 3;
    client.handle(Input::Reply(Reply::Click(Ok(ClickReply::Open {
        prompt: Box::new(next),
    }))));
    client.frame(10_001 * MS);
    client.handle(pointer(PointerPhase::Down, first_at));
    client.handle(pointer(PointerPhase::Up, first_at));
    assert_eq!(
        client.next_command(),
        Some(SessionCommand::Click(ClickRequest {
            decision: decision(),
            revision: 3,
            click: Click::On {
                on: Subject::Object { slot: first },
            },
        }))
    );
}

#[test]
fn undo_is_submitted_once_per_open_decision() {
    let mut client = client();
    let Input::Update(mut update) = priority_button("Next", "To Main 2", true) else {
        unreachable!("priority_button returns a view update");
    };
    let Status::Deciding { decision: open } = &mut update.view.status else {
        unreachable!("priority_button is a decision");
    };
    open.undo = 1;
    let mut next = update.clone();
    let Status::Deciding { decision: open } = &mut next.view.status else {
        unreachable!("the view has a decision");
    };
    open.id.seq += 1;
    let next_id = open.id;
    let undo = |client: &mut Client| {
        for phase in [KeyPhase::Down, KeyPhase::Up] {
            client.handle(Input::Device(DeviceInput::Key(Key {
                code: KeyCode::Z,
                phase,
                modifiers: Modifiers {
                    command: true,
                    ..Modifiers::default()
                },
            })));
        }
        client.next_command()
    };
    client.handle(Input::Update(update));
    client.frame(0);
    assert_eq!(undo(&mut client), Some(SessionCommand::Undo(decision())));
    client.handle(Input::Reply(Reply::DecisionAction {
        decision: decision(),
        result: Ok(()),
    }));
    assert_eq!(undo(&mut client), None);

    client.handle(Input::Update(next));
    client.frame(MS);
    assert_eq!(undo(&mut client), Some(SessionCommand::Undo(next_id)));
}

fn plan_candidate(index: u16, label: &str) -> CandidateView {
    CandidateView {
        label: Msg::literal(label),
        option: Candidate::Plan { index },
        payments: Vec::new(),
        blocks: Vec::new(),
        nth: None,
        text: None,
        targets: Vec::new(),
    }
}

#[test]
fn unheld_payment_plan_offers_candidate_and_cancel_controls() {
    let mut client = client();
    let mut view = ViewBuilder::new().build();
    let mut unheld = prompt(Purpose::Mana, "Pay {1}.", Vec::new(), ShapeBody::Candidates);
    unheld.words.cancel = Msg::literal("Cancel");
    view.status = Status::Deciding {
        decision: DecisionView {
            id: decision(),
            kind: Kind::PaymentPlan,
            candidates: vec![
                plan_candidate(0, "Payment 1"),
                plan_candidate(1, "Payment 2"),
            ],
            resolving: None,
            prompt: Box::new(unheld),
            pass_to: None,
            pass_on: None,
            source: None,
            halt: false,
            cancellable: true,
            undo: 0,
            undo_depth: 0,
            refused: Vec::new(),
            acting_for: None,
            combos: Vec::new(),
        },
    };
    client.handle(Input::Update(Box::new(GameUpdate {
        session: SessionId(1),
        view,
    })));
    let frame = client.frame(0);
    let plan1 = centre(frame, find(frame, Role::Button, "Payment 1"));
    let plan2 = centre(frame, find(frame, Role::Button, "Payment 2"));
    let cancel = centre(frame, find(frame, Role::Button, "Cancel"));

    // Pressing the first candidate sends Choose(0) once while waiting for its reply.
    client.handle(pointer(PointerPhase::Down, plan1));
    client.handle(pointer(PointerPhase::Up, plan1));
    client.handle(pointer(PointerPhase::Down, plan1));
    client.handle(pointer(PointerPhase::Up, plan1));
    assert_eq!(
        client.next_command(),
        Some(SessionCommand::Choose(ChooseRequest {
            decision: decision(),
            index: CandidateIndex(0),
            continuation: None,
        }))
    );
    assert_eq!(client.next_command(), None);

    // A refused decision action lets the player choose another plan.
    client.handle(Input::Reply(Reply::DecisionAction {
        decision: decision(),
        result: Err(SessionError::StaleDecision {
            decision: decision(),
            open: decision(),
        }),
    }));
    client.handle(pointer(PointerPhase::Down, plan2));
    client.handle(pointer(PointerPhase::Up, plan2));
    assert_eq!(
        client.next_command(),
        Some(SessionCommand::Choose(ChooseRequest {
            decision: decision(),
            index: CandidateIndex(1),
            continuation: None,
        }))
    );

    // Cancel answers through SessionCommand::Cancel.
    client.handle(Input::Reply(Reply::DecisionAction {
        decision: decision(),
        result: Err(SessionError::NotCancellable),
    }));
    client.handle(pointer(PointerPhase::Down, cancel));
    client.handle(pointer(PointerPhase::Up, cancel));
    assert_eq!(
        client.next_command(),
        Some(SessionCommand::Cancel(decision()))
    );

    // Primary navigation (Space) answers with the default (first) candidate.
    client.handle(Input::Reply(Reply::DecisionAction {
        decision: decision(),
        result: Err(SessionError::NotCancellable),
    }));
    client.handle(Input::Device(DeviceInput::Nav(kit_ui::input::NavEvent {
        action: kit_ui::input::Nav::Primary,
        phase: kit_ui::input::NavPhase::Down,
    })));
    assert_eq!(
        client.next_command(),
        Some(SessionCommand::Choose(ChooseRequest {
            decision: decision(),
            index: CandidateIndex(0),
            continuation: None,
        }))
    );
}
