//! What a key does once the bindings have made it a navigation action, and what wins when a
//! focused control has its own use for it (`Client::nav_key`): Return presses the focused table
//! card as a click does while Space presses the orange button, Return with nothing shown
//! focused presses the orange button, a slider keeps left and right, the edited text field and
//! a searchable catalog keep their keys until Escape leaves the field, Escape closes a sheet and
//! then hides the focus, and the arrows in a menu stay in the menu.

use app_client::command::{Request, SessionCommand};
use app_client::{Client, Input};
use app_screens::screens::settings::Message as SettingsMessage;
use kit_frame::frame::{Frame, Place, Role, StateBits};
use kit_ui::element::Action;
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{Button, Key, KeyCode, KeyPhase, Modifiers, PointerPhase, TextChange};
use vellum_messages::Msg;
use vellum_protocol::prompt::{
    ButtonId, ButtonKind, Click, ClickRequest, Marked, Pile, PlaceName, PromptButton, Purpose,
    ShapeBody,
};
use vellum_protocol::protocol::{ObjectId, Side, Status, ZoneName};
use vellum_protocol::script::{Mark, Subject};
use vellum_protocol::testing;

use super::flat_layer::{centre, client, deciding, find, pointer, prompt};
use super::manual::{client_at_table, middle, table_view};

/// A millisecond, in the nanoseconds `Client::frame` takes.
const MS: u64 = 1_000_000;

/// The frame at `now`, prepared first as a host prepares every frame.
fn tick(client: &mut Client, now: u64) -> &Frame {
    client.prepare(now);
    client.frame(now)
}

/// Presses and releases `code` with no modifier held.
fn press(client: &mut Client, code: KeyCode) {
    for phase in [KeyPhase::Down, KeyPhase::Up] {
        client.handle(Input::Device(DeviceInput::Key(Key {
            code,
            phase,
            modifiers: Modifiers::default(),
        })));
    }
}

/// The clicks the client has queued since the last call.
fn clicks(client: &mut Client) -> Vec<Click> {
    std::iter::from_fn(|| client.next_command())
        .filter_map(|command| match command {
            SessionCommand::Click(ClickRequest { click, .. }) => Some(click),
            _ => None,
        })
        .collect()
}

/// A mana payment on the sample table that the viewer's Counterspell in hand may be used for,
/// played out and drawn, and that card's slot. Its orange button is "Auto Pay".
fn paying() -> (Client, ObjectId) {
    let Input::Update(mut update) = deciding(prompt("Pay {1}{U}")) else {
        unreachable!("`deciding` makes an update")
    };
    let slot = (update.view.objects.iter())
        .find(|object| {
            object.zone == ZoneName::Hand
                && object.owner == Side::YOU
                && object.name.as_deref() == Some("Counterspell")
        })
        .expect("the sample hand holds a Counterspell")
        .slot;
    let Status::Deciding { decision } = &mut update.view.status else {
        unreachable!("`deciding` decides")
    };
    decision.prompt.marks = vec![Marked {
        on: Subject::Object { slot },
        mark: Mark::Eligible,
    }];
    let mut client = client();
    client.handle(Input::Update(update));
    tick(&mut client, 0);
    tick(&mut client, MS);
    tick(&mut client, 2 * MS);
    while client.next_command().is_some() {}
    (client, slot)
}

/// Puts the focus on the table card of `slot` and shows its highlight, as the move keys do.
fn focus_card(client: &mut Client, slot: ObjectId) {
    let frame = tick(client, 3 * MS);
    let card = (frame.resolved.iter())
        .find(|element| {
            element.role == Role::Card
                && element.place != Place::Layer
                && element.id.0 == u32::from(slot.0)
        })
        .expect("the card is drawn on the table");
    let (id, place) = (card.id, card.place);
    client.set_focus(id, place);
    client.show_focus();
    tick(client, 4 * MS);
}

#[test]
fn return_presses_the_focused_card_and_space_the_orange_button() {
    let (mut client, slot) = paying();
    focus_card(&mut client, slot);
    press(&mut client, KeyCode::Enter);
    assert_eq!(
        clicks(&mut client),
        [Click::On {
            on: Subject::Object { slot }
        }],
        "Return clicks the focused card"
    );

    let (mut client, slot) = paying();
    focus_card(&mut client, slot);
    press(&mut client, KeyCode::Space);
    assert_eq!(
        clicks(&mut client),
        [Click::Button {
            button: ButtonId::Auto
        }],
        "Space presses the orange button, whatever is focused"
    );
}

#[test]
fn return_with_nothing_shown_focused_presses_the_orange_button() {
    let (mut client, _) = paying();
    assert!(!client.focus_shown());
    press(&mut client, KeyCode::Enter);
    assert_eq!(
        clicks(&mut client),
        [Click::Button {
            button: ButtonId::Auto
        }]
    );
}

/// The settings sheet open over a game on its Audio tab, the sheet drawn in full.
fn audio_sheet() -> (Client, u64) {
    let mut client = client();
    client.handle(deciding(prompt("Pay {1}{U}")));
    client.dispatch(&Action::new(SettingsMessage::Open));
    let mut now = MS;
    for _ in 0..200 {
        tick(&mut client, now);
        now += 16 * MS;
    }
    let frame = client.frame(now);
    let audio = centre(frame, find(frame, Role::Button, "Audio"));
    client.handle(pointer(PointerPhase::Down, audio));
    client.handle(pointer(PointerPhase::Up, audio));
    for _ in 0..60 {
        tick(&mut client, now);
        now += 16 * MS;
    }
    (client, now)
}

#[test]
fn a_focused_slider_keeps_left_and_right() {
    let (mut client, now) = audio_sheet();
    let frame = client.frame(now);
    let music = find(frame, Role::Slider, "Music");
    let (slider, at) = (frame.resolved[music].id, centre(frame, music));
    // A press on the slider focuses it (and sets its level there).
    client.handle(pointer(PointerPhase::Down, at));
    client.handle(pointer(PointerPhase::Up, at));
    tick(&mut client, now + MS);
    while client.next_request().is_some() {}
    for code in [KeyCode::ArrowRight, KeyCode::ArrowLeft] {
        press(&mut client, code);
        let saved = std::iter::from_fn(|| client.next_request())
            .any(|request| matches!(request, Request::SaveSettings(_)));
        assert!(saved, "{code:?} moves the slider");
        tick(&mut client, now + 2 * MS);
        assert_eq!(
            client.focus().map(|focus| focus.id),
            Some(slider),
            "{code:?} leaves the focus on the slider"
        );
    }
}

#[test]
fn escape_closes_the_sheet_and_then_hides_the_focus() {
    let mut client = client();
    client.handle(deciding(prompt("Pay {1}{U}")));
    tick(&mut client, 0);
    tick(&mut client, MS);
    // A move key shows the focus.
    press(&mut client, KeyCode::ArrowRight);
    assert!(client.focus_shown(), "a move shows the focus");
    client.dispatch(&Action::new(SettingsMessage::Open));
    let mut now = 2 * MS;
    for _ in 0..200 {
        tick(&mut client, now);
        now += 16 * MS;
    }
    let open = |client: &mut Client, now| {
        let frame = tick(client, now);
        (frame.resolved.iter()).any(|element| frame.name(element.name) == "Gameplay")
    };
    assert!(open(&mut client, now), "the sheet is open");
    press(&mut client, KeyCode::Escape);
    assert!(
        !open(&mut client, now + MS),
        "the first Escape closes the sheet"
    );
    assert!(
        client.focus_shown(),
        "closing the sheet keeps the focus shown"
    );
    press(&mut client, KeyCode::Escape);
    assert!(!client.focus_shown(), "the second Escape hides the focus");
    assert!(client.focus().is_some(), "the hidden focus is kept");
}

/// A card-name prompt, whose catalog has a search field that takes the focus when it opens.
fn naming() -> Client {
    let entries = [
        "Dandân",
        "Island",
        "Memory Lapse",
        "Magical Hack",
        "Brainstorm",
    ];
    let mut prompt = testing::prompt(
        vellum_protocol::prompt::Purpose::CardName,
        "Choose a card name.",
        vec![PromptButton {
            id: ButtonId::Confirm,
            label: Msg::literal("Submit 0"),
            caption: Msg::default(),
            enabled: false,
            primary: true,
            kind: vellum_protocol::prompt::ButtonKind::Other,
        }],
        ShapeBody::Catalog {
            entries: entries.map(Msg::literal).to_vec(),
            mana: None,
            chosen: None,
        },
    );
    prompt.revision = 2;
    let mut client = client();
    client.handle(deciding(prompt));
    tick(&mut client, 0);
    client
}

#[test]
fn the_edited_field_and_the_catalog_keep_their_keys_until_escape() {
    let mut client = naming();
    let field = |client: &mut Client, now| {
        let frame = tick(client, now);
        let field = find(frame, Role::Field, "Filter...");
        frame.resolved[field].state.has(StateBits::FOCUSED)
    };
    assert!(field(&mut client, MS), "the search field takes the focus");
    client.handle(Input::Device(DeviceInput::Text(TextChange::Replace(
        "ma".to_owned(),
    ))));
    tick(&mut client, 2 * MS);
    // The left and right keys move the field's caret, and the focus stays in the field.
    for code in [KeyCode::ArrowLeft, KeyCode::ArrowRight] {
        press(&mut client, code);
        assert!(field(&mut client, 3 * MS), "{code:?} stays in the field");
        assert!(!client.focus_shown(), "{code:?} moves no focus");
    }
    // Down moves the catalog's highlight to the second match, Magical Hack, which Return picks.
    press(&mut client, KeyCode::ArrowDown);
    assert!(field(&mut client, 4 * MS), "Down stays in the field");
    press(&mut client, KeyCode::Enter);
    assert_eq!(clicks(&mut client), [Click::Entry { index: 3 }]);
    // Escape leaves the field.
    press(&mut client, KeyCode::Escape);
    assert!(!field(&mut client, 5 * MS), "Escape leaves the field");
}

#[test]
fn the_arrows_in_a_menu_stay_in_the_menu() {
    let (mut client, frame) = client_at_table(&table_view());
    let angel = middle(&frame, Role::Card, "Serra Angel");
    client.handle(super::manual::pointer(
        PointerPhase::Down,
        angel,
        Button::Secondary,
    ));
    let focused_row = |client: &mut Client, now| {
        let frame = tick(client, now);
        (frame.resolved.iter())
            .find(|element| element.state.has(StateBits::FOCUSED))
            .map(|element| (element.role, frame.name(element.name).to_owned()))
    };
    let (role, first) = focused_row(&mut client, MS).expect("the menu's first row is focused");
    assert_eq!(role, Role::MenuItem);
    let mut seen = vec![first];
    for step in 0..6_u64 {
        let code = if step % 3 == 2 {
            KeyCode::ArrowUp
        } else {
            KeyCode::ArrowDown
        };
        press(&mut client, code);
        let (role, name) = focused_row(&mut client, (2 + step) * MS)
            .unwrap_or_else(|| panic!("{code:?} left the menu with nothing focused"));
        assert_eq!(
            role,
            Role::MenuItem,
            "{code:?} moved off the menu to {name:?}"
        );
        seen.push(name);
    }
    assert!(
        seen.windows(2).any(|pair| pair[0] != pair[1]),
        "the arrows move through the rows: {seen:?}"
    );
}

/// A `Split` tray prompt over the sample table: the hand cards stay in hand (not in the tray)
/// and are non-interactive, while the prompt's primary button is `"Done"`.
fn split_prompt() -> Client {
    let Input::Update(mut update) = deciding(prompt("Scry 2")) else {
        unreachable!("`deciding` makes an update")
    };
    let library_cards: Vec<ObjectId> = (update.view.objects.iter())
        .filter(|object| object.zone == ZoneName::Library && object.owner == Side::YOU)
        .take(2)
        .map(|object| object.slot)
        .collect();
    assert_eq!(library_cards.len(), 2, "the sample library holds two cards");
    let Status::Deciding { decision } = &mut update.view.status else {
        unreachable!("`deciding` decides")
    };
    decision.prompt.purpose = Purpose::Move;
    decision.prompt.buttons = vec![PromptButton {
        id: ButtonId::Confirm,
        label: Msg::literal("Done"),
        caption: Msg::default(),
        enabled: true,
        primary: true,
        kind: ButtonKind::Other,
    }];
    decision.prompt.body = ShapeBody::Split {
        piles: vec![
            Pile {
                label: Msg::literal("Top"),
                place: Some(PlaceName::OnTop),
                cards: library_cards,
                exactly: None,
                closed: false,
            },
            Pile {
                label: Msg::literal("Bottom"),
                place: Some(PlaceName::Bottom),
                cards: Vec::new(),
                exactly: None,
                closed: false,
            },
        ],
    };
    let mut client = client();
    client.handle(Input::Update(update));
    client
}

#[test]
fn first_move_with_non_interactive_hand_focuses_the_primary_button() {
    let mut client = split_prompt();
    tick(&mut client, 0);
    let frame = tick(&mut client, 5_000 * MS);
    let done = frame.resolved[find(frame, Role::Button, "Done")].id;
    let targets = client.focus_targets();
    let hand: Vec<_> = (targets.iter())
        .filter(|target| target.group == kit_scene::targets::Group::Table(1))
        .collect();
    assert!(!hand.is_empty(), "the hand cards are listed as targets");
    assert!(
        hand.iter().all(|target| !target.interactive),
        "hand cards are non-interactive while a tray prompt is open: {hand:?}"
    );
    let initial = client
        .initial_focus_target(&targets)
        .expect("initial_focus_target picks the primary button");
    assert_eq!(
        (targets[initial].id, targets[initial].place),
        (done, Place::Layer),
        "initial focus should land on the primary button instead of a non-interactive hand card"
    );
}
