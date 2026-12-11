//! A crowded battlefield row on the landscape layout of a short phone, whose cards cannot all
//! keep a touch target at the row's least size, stands as one pile (`client/AGENTS.md`, "Sizes
//! on a phone"). A tap on the pile opens the viewer listing every card of the row, and a tap on
//! a card there does what a tap on it on the table would.

use app_client::Input;
use app_client::command::SessionCommand;
use app_client::driver::Recording;
use app_client::{Client, Config};
use glam::Vec2;
use kit_frame::frame::{Frame, Role};
use kit_scene::hit::{bounds, uncovered};
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{Button, Insets, Modifiers, Pointer, PointerKind, PointerPhase, Size};
use vellum_card_records::{TokenMakers, fixture_message};
use vellum_protocol::GameUpdate;
use vellum_protocol::ipc::FixtureMessage;
use vellum_protocol::prompt::{Click, ClickRequest, Marked};
use vellum_protocol::protocol::{CardType, DecisionView, Kind, ObjectId, Side, Status, ZoneName};
use vellum_protocol::script::{Mark, Subject};
use vellum_protocol::testing::ViewBuilder;

use super::flat_layer::{decision, prompt};

/// A millisecond, in the nanoseconds `Client::frame` takes.
const MS: u64 = 1_000_000;

/// A 667 by 375 point iPhone held sideways, which takes the landscape layout.
const WINDOW: Size = Size {
    width: 667.0,
    height: 375.0,
};

/// Twelve lands, six names each untapped and tapped, so that no two pile together.
const LANDS: [&str; 6] = [
    "Island",
    "Plains",
    "Tundra",
    "Seachrome Coast",
    "Strip Mine",
    "Spara's Headquarters",
];

/// The viewer paying a mana cost, with twelve lands it may tap, each marked eligible.
pub(super) fn paying_with_lands() -> GameUpdate {
    let mut builder = ViewBuilder::new();
    for _ in 0..5 {
        builder.card(ZoneName::Library, Side::YOU, "Island");
    }
    builder.card(ZoneName::Hand, Side::YOU, "Counterspell");
    for tapped in [false, true] {
        for name in LANDS {
            let land = builder.card(ZoneName::Battlefield, Side::YOU, name);
            land.types = vec![CardType::Land];
            land.tapped = tapped;
        }
    }
    let mut update = builder.update();
    let mut prompt = prompt("Pay {1}{U}");
    prompt.marks = (update.view.objects.iter())
        .filter(|object| object.zone == ZoneName::Battlefield)
        .map(|object| Marked {
            on: Subject::Object { slot: object.slot },
            mark: Mark::Eligible,
        })
        .collect();
    update.view.status = Status::Deciding {
        decision: DecisionView {
            id: decision(),
            kind: Kind::ManaPayment,
            candidates: Vec::new(),
            resolving: None,
            prompt: Box::new(prompt),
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
    update
}

pub(super) fn client(update: GameUpdate) -> Client {
    let message = fixture_message(&[FixtureMessage::game_update(&update)], TokenMakers::NONE);
    let records = Recording(vec![message])
        .card_records()
        .expect("the records can be read")
        .expect("the recording holds records");
    let mut client = Client::new(
        crate::test_data::data(),
        Config {
            elements: 2048,
            draws: 4096,
            name_bytes: 65_536,
        },
    );
    client.handle(Input::Device(DeviceInput::Surface {
        size: WINDOW,
        scale: 2.0,
        safe_area: Insets::default(),
    }));
    client.handle(Input::Cards(Box::new(records)));
    client.handle(Input::Update(Box::new(update)));
    client.frame(0);
    client
}

/// A tap of one finger at `at`.
fn tap(client: &mut Client, at: Vec2) {
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        client.handle(Input::Device(DeviceInput::Pointer(Pointer {
            id: 1,
            kind: PointerKind::Touch,
            phase,
            position: at,
            button: Button::Primary,
            wheel: Vec2::ZERO,
            modifiers: Modifiers::default(),
        })));
    }
}

/// The clicks the client queued since the last call, in order.
fn clicks(client: &mut Client) -> Vec<Click> {
    std::iter::from_fn(|| client.next_command())
        .filter_map(|command| match command {
            SessionCommand::Click(ClickRequest { click, .. }) => Some(click),
            _ => None,
        })
        .collect()
}

/// The middle of the uncovered part of each card of the table a touch can reach.
fn reachable(frame: &Frame) -> Vec<(u32, Vec2)> {
    (0..frame.resolved.len())
        .filter(|&index| frame.resolved[index].role == Role::Card)
        .filter_map(|index| {
            let index = u32::try_from(index).expect("few elements");
            let rect = uncovered(frame, index)?;
            (rect.width >= 1.0 && rect.height >= 1.0).then(|| {
                (
                    frame.resolved[index as usize].id.0,
                    Vec2::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0),
                )
            })
        })
        .collect()
}

/// The viewer's boxes in `frame`, by the names the viewer gives them ("Island #8").
fn boxes(frame: &Frame) -> Vec<(String, Vec2)> {
    (frame.resolved.iter())
        .filter(|element| element.role == Role::Region)
        .filter_map(|element| {
            let name = frame.name(element.name);
            let (card, slot) = name.rsplit_once(" #")?;
            (LANDS.contains(&card) && slot.parse::<u16>().is_ok()).then(|| {
                let rect = bounds(element);
                (
                    name.to_owned(),
                    Vec2::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0),
                )
            })
        })
        .collect()
}

#[test]
fn a_crowded_land_row_opens_in_the_viewer_whose_lands_tap_as_on_the_table() {
    let mut client = client(paying_with_lands());
    let mut now = 16 * MS;
    let frame = client.frame(now).clone();
    let lands: Vec<u32> = (frame.resolved.iter())
        .filter(|element| element.role == Role::Card)
        .filter(|element| LANDS.contains(&frame.name(element.name)))
        .map(|element| element.id.0)
        .collect();
    assert_eq!(lands.len(), 12, "every land is drawn");
    let reached: Vec<_> = (reachable(&frame).into_iter())
        .filter(|(id, _)| lands.contains(id))
        .collect();
    // The pile's top card takes the touch, and so does the edge of a tapped land peeking out
    // from under it: either opens the viewer.
    assert!(!reached.is_empty(), "the pile can be touched");
    assert!(boxes(&frame).is_empty(), "no viewer is open yet");

    tap(&mut client, reached[0].1);
    now += 16 * MS;
    client.frame(now);
    now += 1_000 * MS;
    let frame = client.frame(now).clone();
    assert_eq!(clicks(&mut client), Vec::new(), "the pile only opens");
    let listed = boxes(&frame);
    assert_eq!(listed.len(), 12, "the viewer lists every land: {listed:?}");

    let (name, at) = (listed.iter())
        .find(|(name, _)| name.starts_with("Tundra #"))
        .expect("the viewer lists the Tundra");
    let slot: u16 = name
        .rsplit_once(" #")
        .expect("named by slot")
        .1
        .parse()
        .expect("a slot");
    tap(&mut client, *at);
    now += 16 * MS;
    client.frame(now);
    assert_eq!(
        clicks(&mut client),
        vec![Click::On {
            on: Subject::Object {
                slot: ObjectId(slot)
            }
        }],
        "the Tundra is tapped as a tap on the table taps it"
    );
}
