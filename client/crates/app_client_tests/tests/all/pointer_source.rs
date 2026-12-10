//! One source of where the pointer is (`Client::confirm`, `Client::inspect_focused`): Confirm on
//! the focused thing does what a click on it does, the readers of hover follow the focus while
//! its highlight shows and the mouse once the mouse moves, and a Confirm does not hide the
//! highlight.

use app_client::command::SessionCommand;
use app_client::{Client, Input};
use glam::Vec2;
use kit_frame::frame::{ElementId, Frame, Place, Role, StateBits};
use kit_scene::hit::uncovered;
use kit_ui::input::{Insets, PointerPhase};
use vellum_protocol::prompt::{Click, ClickRequest, Marked, Purpose, ShapeBody};
use vellum_protocol::protocol::{CardType, Kind, ObjectId, Side, Status, ZoneName};
use vellum_protocol::script::{Mark, Subject};

use super::flat_layer::{deciding, pointer, prompt};
use super::touch::{client_in, inspected};

/// A millisecond, in the nanoseconds `Client::frame` takes.
const MS: u64 = 1_000_000;

const WINDOW: kit_ui::input::Size = kit_ui::input::Size {
    width: 1600.0,
    height: 900.0,
};

/// The sample table with the viewer deciding a prompt of `kind` and `purpose`, its `marks`
/// drawn eligible, its view played out and its prompt drawn.
fn deciding_with(kind: Kind, purpose: Purpose, marks: &[Subject]) -> Client {
    let Input::Update(mut update) = deciding(prompt("Pay {1}{U}")) else {
        unreachable!("`deciding` is an update")
    };
    let Status::Deciding { decision } = &mut update.view.status else {
        unreachable!("`deciding` decides")
    };
    decision.kind = kind;
    decision.prompt.purpose = purpose;
    if kind == Kind::Target {
        decision.prompt.body = ShapeBody::Pick {
            tray: Vec::new(),
            least: 1,
            most: 1,
            picked: Vec::new(),
            warned: Vec::new(),
            blocked: Vec::new(),
        };
    }
    decision.prompt.marks = (marks.iter())
        .map(|&on| Marked {
            on,
            mark: Mark::Eligible,
        })
        .collect();
    let mut client = client_in(*update, WINDOW, Insets::default());
    tick(&mut client, MS);
    tick(&mut client, 2 * MS);
    client
}

/// A payment that the viewer's Counterspell and Plains in hand may be used for.
fn paying() -> Client {
    let view = vellum_protocol::testing::ViewBuilder::sample().build();
    let marks = ["Counterspell", "Plains"].map(|name| object(slot_named(&view.objects, name)));
    deciding_with(Kind::ManaPayment, Purpose::Mana, &marks)
}

/// The slot and name of the sample table's first creature on the battlefield.
fn creature() -> (ObjectId, String) {
    let view = vellum_protocol::testing::ViewBuilder::sample().build();
    let creature = (view.objects.iter())
        .find(|object| {
            object.zone == ZoneName::Battlefield && object.types.contains(&CardType::Creature)
        })
        .expect("the sample has a creature");
    let name = creature.name.clone().expect("the creature is face up");
    (creature.slot, name)
}

/// A target prompt that may take either player or the first creature on the battlefield.
fn targeting() -> Client {
    let (creature, _) = creature();
    let marks = [
        Subject::Player { player: Side::YOU },
        Subject::Player {
            player: Side::OPPONENT,
        },
        Subject::Object { slot: creature },
    ];
    deciding_with(Kind::Target, Purpose::Target, &marks)
}

fn slot_named(objects: &[vellum_protocol::protocol::ObjectView], name: &str) -> ObjectId {
    (objects.iter())
        .find(|object| object.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("the sample has a {name}"))
        .slot
}

fn object(slot: ObjectId) -> Subject {
    Subject::Object { slot }
}

/// The frame at `now`, prepared first as a host prepares every frame.
fn tick(client: &mut Client, now: u64) -> Frame {
    client.prepare(now);
    client.frame(now).clone()
}

/// The element of `role` whose name `name` accepts, as focus and a press know it: its id, its
/// place and the middle of its uncovered part, where the probe driver's `Page::press` presses.
fn element(frame: &Frame, role: Role, name: impl Fn(&str) -> bool) -> (ElementId, Place, Vec2) {
    let index = (frame.resolved.iter())
        .position(|element| element.role == role && name(frame.name(element.name)))
        .unwrap_or_else(|| {
            let names: Vec<&str> = (frame.resolved.iter())
                .filter(|element| element.role == role)
                .map(|element| frame.name(element.name))
                .collect();
            panic!("no such {role:?} among {names:?}")
        });
    let rect = uncovered(frame, u32::try_from(index).unwrap()).expect("it can be pressed");
    let element = &frame.resolved[index];
    let press = Vec2::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
    (element.id, element.place, press)
}

/// What a press changed: the commands queued, and the names of what the next frame draws,
/// excluding the focus highlight mark that Confirm shows while a mouse click does not.
fn outcome(client: &mut Client, now: u64) -> (Vec<SessionCommand>, Vec<String>) {
    let commands = std::iter::from_fn(|| client.next_command()).collect();
    let frame = tick(client, now);
    let mut names: Vec<String> = (frame.resolved.iter())
        .filter(|element| !(element.role == Role::Mark && frame.name(element.name) == "focused"))
        .map(|element| frame.name(element.name).to_owned())
        .collect();
    names.sort();
    (commands, names)
}

/// Presses the element `pick` finds in one client by a click, and in another made the same
/// way by focusing it and confirming, and checks that both did the same. Returns the
/// commands the press queued.
fn confirm_presses_as_a_click(
    make: fn() -> Client,
    pick: impl Fn(&Frame) -> (ElementId, Place, Vec2),
) -> Vec<SessionCommand> {
    let mut clicked = make();
    let (_, _, at) = pick(&tick(&mut clicked, 3 * MS));
    clicked.handle(pointer(PointerPhase::Down, at));
    clicked.handle(pointer(PointerPhase::Up, at));
    let clicked = outcome(&mut clicked, 4 * MS);

    let mut confirmed = make();
    let (id, place, _) = pick(&tick(&mut confirmed, 3 * MS));
    confirmed.set_focus(id, place);
    confirmed.confirm();
    assert!(confirmed.focus_shown(), "a Confirm shows the highlight");
    let confirmed = outcome(&mut confirmed, 4 * MS);
    assert_eq!(confirmed, clicked);
    clicked.0
}

fn clicks(commands: &[SessionCommand]) -> Vec<Click> {
    (commands.iter())
        .filter_map(|command| match command {
            SessionCommand::Click(ClickRequest { click, .. }) => Some(*click),
            _ => None,
        })
        .collect()
}

#[test]
fn confirm_on_a_hand_card_uses_it_as_a_click_does() {
    for name in ["Counterspell", "Plains"] {
        let commands =
            confirm_presses_as_a_click(paying, |frame| element(frame, Role::Card, |n| n == name));
        assert!(
            matches!(clicks(&commands)[..], [Click::On { .. }]),
            "{name}: {commands:?}"
        );
    }
}

#[test]
fn confirm_on_a_button_presses_it_as_a_click_does() {
    let commands = confirm_presses_as_a_click(paying, |frame| {
        element(frame, Role::Button, |n| n == "Cancel")
    });
    assert!(
        matches!(clicks(&commands)[..], [Click::Button { .. }]),
        "{commands:?}"
    );
}

#[test]
fn confirm_on_a_player_or_a_creature_picks_it_as_a_click_does() {
    let commands = confirm_presses_as_a_click(targeting, |frame| {
        element(frame, Role::Player, |name| name.contains("pponent"))
    });
    assert_eq!(
        clicks(&commands),
        [Click::On {
            on: Subject::Player {
                player: Side::OPPONENT
            }
        }]
    );
    let (_, name) = creature();
    let commands =
        confirm_presses_as_a_click(targeting, |frame| element(frame, Role::Card, |n| n == name));
    assert!(
        matches!(clicks(&commands)[..], [Click::On { .. }]),
        "{commands:?}"
    );
}

#[test]
fn confirm_on_a_pile_opens_it_as_a_click_does() {
    confirm_presses_as_a_click(paying, |frame| {
        element(frame, Role::Pile, |name| name == "Your graveyard")
    });
}

/// The names of the cards drawn hovered in `frame`.
fn hovered(frame: &Frame) -> Vec<String> {
    (frame.resolved.iter())
        .filter(|element| element.role == Role::Card && element.state.has(StateBits::HOVERED))
        .map(|element| frame.name(element.name).to_owned())
        .collect()
}

#[test]
fn hover_follows_a_shown_focus_and_the_mouse_once_it_moves() {
    let mut client = paying();
    let frame = tick(&mut client, 3 * MS);
    let (plains, plains_place, _) = element(&frame, Role::Card, |name| name == "Plains");
    let (_, _, counterspell) = element(&frame, Role::Card, |name| name == "Counterspell");
    client.set_focus(plains, plains_place);
    client.show_focus();
    tick(&mut client, 4 * MS);
    let frame = tick(&mut client, 5 * MS);
    assert_eq!(hovered(&frame), ["Plains"], "the focused card is hovered");
    // The hand card rises under the focus as under the mouse.
    assert_eq!(client.pointer().hovered(), Some(plains.0 as usize));
    assert!(
        frame
            .lifted
            .iter()
            .any(|lifted| frame.resolved[lifted.element as usize].id == plains),
        "the focused hand card lifts"
    );
    // A focused battlefield card shows enlarged in the inspector, as a hovered one does.
    let (_, name) = creature();
    let (angel, angel_place, _) = element(&frame, Role::Card, |n| n == name);
    client.set_focus(angel, angel_place);
    tick(&mut client, 6 * MS);
    let frame = tick(&mut client, 7 * MS);
    assert_eq!(inspected(&frame).as_deref(), Some(name.as_str()));

    // Moving the mouse hides the highlight and hover goes back to the mouse.
    client.handle(pointer(PointerPhase::Move, counterspell));
    assert!(!client.focus_shown());
    tick(&mut client, 8 * MS);
    let frame = tick(&mut client, 9 * MS);
    assert_eq!(hovered(&frame), ["Counterspell"]);
    assert_eq!(client.focus().map(|focus| focus.id), Some(angel));
}

#[test]
fn inspect_shows_the_focused_card_at_once_and_again_hides_it() {
    let mut client = paying();
    let frame = tick(&mut client, 3 * MS);
    let (plains, place, _) = element(&frame, Role::Card, |name| name == "Plains");
    client.set_focus(plains, place);
    client.inspect_focused();
    assert!(client.focus_shown());
    tick(&mut client, 4 * MS);
    let frame = tick(&mut client, 5 * MS);
    assert_eq!(inspected(&frame).as_deref(), Some("Plains"));
    client.inspect_focused();
    client.hide_focus();
    tick(&mut client, 6 * MS);
    let frame = tick(&mut client, 7 * MS);
    assert_eq!(inspected(&frame), None);
}
