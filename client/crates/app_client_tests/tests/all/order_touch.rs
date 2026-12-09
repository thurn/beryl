//! Replays the touches from the Halimar Depths capture at their recorded times. The
//! interface checks cannot assert the slot a drag previews or the command it sends.

use app_client::command::{Reply, Request, SessionCommand};
use app_client::driver::Recording;
use app_client::{Client, Input};
use game_probe::story::{Body, Story};
use glam::Vec2;
use kit_frame::frame::{Frame, PaintBand, Role, StateBits};
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::PointerPhase::{self, Cancel, Down, Move, Up};
use kit_ui::input::{Key, KeyCode, KeyPhase, Modifiers};
use vellum_protocol::prompt::{ButtonId, Click, ClickReply, ClickRequest, PromptView, ShapeBody};
use vellum_protocol::protocol::{DecisionId, ObjectId, Status};
use vellum_protocol::script::Subject;

use super::flat_layer::{centre, edges, find};
use super::touch::{client_in, finger};

const MS: u64 = 1_000_000;
const MAGICAL_HACK: u16 = 46;
const METAMORPHOSE: u16 = 48;
const MEMORY_LAPSE: u16 = 274;

pub(super) fn captured_order() -> (Client, DecisionId, PromptView) {
    let stories = app_client::stories::embedded();
    let source = stories
        .iter()
        .find(|source| source.name == "story/game_table/halimar-depths-ipad")
        .expect("the Halimar Depths capture");
    let story = Story::parse(&source.text).unwrap();
    let Body::Capture { capture, .. } = story.body else {
        panic!("the story replays the report's captured view");
    };
    let update = Recording(capture.messages).views().unwrap().pop().unwrap();
    let Status::Deciding { decision } = &update.view.status else {
        panic!("Halimar Depths asks for the library order");
    };
    let (id, prompt) = (decision.id, (*decision.prompt).clone());
    let mut client = client_in(update, story.header.window, story.safe_area.unwrap());
    client.frame(capture.at);
    commands(&mut client);
    (client, id, prompt)
}

fn touch(client: &mut Client, at_ms: u64, phase: PointerPhase, x: f32, y: f32) {
    client.frame(at_ms * MS);
    client.handle(finger(1, phase, Vec2::new(x, y)));
    client.frame(at_ms * MS);
}

#[derive(Clone, Copy)]
struct TrayCoordinates {
    left: Vec2,
    scale: Vec2,
}

impl TrayCoordinates {
    fn at_rest(frame: &Frame) -> Self {
        let first = card_index(frame, MEMORY_LAPSE);
        let left = centre(frame, first);
        let right = centre(frame, card_index(frame, MAGICAL_HACK));
        let (_, top, _, bottom) = edges(frame, first);
        // The capture's first and last slots were centred at x = 410 and 771, and the
        // cards covered y = 226 to 460. Keep the finger in the same part of the new tray.
        Self {
            left,
            scale: Vec2::new((right.x - left.x) / 361.0, (bottom - top) / 234.0),
        }
    }

    fn touch(self, client: &mut Client, at_ms: u64, phase: PointerPhase, x: f32, y: f32) {
        let local = self.left + (Vec2::new(x, y) - Vec2::new(410.0, 343.0)) * self.scale;
        touch(client, at_ms, phase, local.x, local.y);
    }

    fn moves(self, client: &mut Client, points: &[(u64, f32, f32)]) {
        for &(at_ms, x, y) in points {
            self.touch(client, at_ms, Move, x, y);
        }
    }
}

pub(super) fn card_index(frame: &Frame, id: u16) -> usize {
    frame
        .resolved
        .iter()
        .position(|element| element.role == Role::Card && element.id.0 == u32::from(id))
        .expect("the card is in the order tray")
}

fn card_x(client: &mut Client, at_ms: u64, id: u16) -> f32 {
    let frame = client.frame(at_ms * MS);
    centre(frame, card_index(frame, id)).x
}

fn assert_preview_above_shade(client: &mut Client, at_ms: u64) {
    let frame = client.frame(at_ms * MS);
    let card = &frame.resolved[card_index(frame, METAMORPHOSE)];
    assert!(card.state.has(StateBits::MOVING));
    assert_eq!(PaintBand::of(card), PaintBand::ShownObjects);
    let held = &frame.resolved[card_index(frame, MEMORY_LAPSE)];
    assert_eq!(PaintBand::of(held), PaintBand::Dragged);
}

fn commands(client: &mut Client) -> Vec<ClickRequest> {
    std::iter::from_fn(|| client.next_command())
        .filter_map(|command| match command {
            SessionCommand::Click(request) => Some(request),
            _ => None,
        })
        .collect()
}

fn assert_no_text_entry(client: &mut Client) {
    assert!(
        !std::iter::from_fn(|| client.next_request()).any(|request| {
            matches!(
                request,
                Request::BeginTextEntry { .. } | Request::FreezeFrame
            )
        })
    );
}

fn reply(client: &mut Client, prompt: &mut PromptView, order: [u16; 3]) {
    let ShapeBody::Split { piles } = &mut prompt.body else {
        panic!("the session still presents an order tray");
    };
    prompt.revision += 1;
    piles[1].cards = order.map(ObjectId).to_vec();
    client.handle(Input::Reply(Reply::Click(Ok(ClickReply::Open {
        prompt: Box::new(prompt.clone()),
    }))));
}

fn drop(decision: DecisionId, revision: u32, slot: u16, at: u16) -> ClickRequest {
    ClickRequest {
        decision,
        revision,
        click: Click::Drop {
            on: Subject::Object {
                slot: ObjectId(slot),
            },
            pile: 1,
            at,
        },
    }
}

#[test]
fn ipad_order_cards_previews_drops_in_both_directions() {
    let (mut client, decision, mut prompt) = captured_order();
    let tray = TrayCoordinates::at_rest(client.frame(609_424 * MS));
    let left = card_x(&mut client, 609_424, MEMORY_LAPSE);
    let right = card_x(&mut client, 609_424, MAGICAL_HACK);

    // The first reported drag takes Magical Hack from the right into the middle.
    tray.touch(&mut client, 609_425, Down, 790.0, 332.0);
    tray.moves(
        &mut client,
        &[
            (609_455, 781.5, 329.5),
            (609_571, 677.5, 330.0),
            (609_654, 574.5, 364.5),
            (609_771, 512.5, 385.5),
            (610_138, 516.5, 334.5),
        ],
    );
    let preview = card_x(&mut client, 610_171, METAMORPHOSE);
    assert!(
        (preview - right).abs() < 1.0,
        "preview x={preview}, right slot x={right}"
    );
    assert!(commands(&mut client).is_empty(), "the preview is local");
    tray.touch(&mut client, 610_191, Up, 514.5, 337.0);
    assert_eq!(commands(&mut client), [drop(decision, 0, MAGICAL_HACK, 1)]);
    reply(
        &mut client,
        &mut prompt,
        [MEMORY_LAPSE, MAGICAL_HACK, METAMORPHOSE],
    );

    // The player then took the left card outside the tray and back into the middle.
    tray.touch(&mut client, 611_909, Down, 388.5, 331.5);
    tray.moves(
        &mut client,
        &[
            (611_955, 384.0, 334.0),
            (611_973, 384.0, 346.5),
            (612_271, 288.0, 582.0),
            (612_504, 415.5, 405.0),
            (612_621, 587.0, 359.0),
            (613_023, 660.0, 342.0),
        ],
    );
    assert!((card_x(&mut client, 613_056, MAGICAL_HACK) - left).abs() < 1.0);
    tray.touch(&mut client, 613_088, Up, 657.5, 340.0);
    assert_eq!(commands(&mut client), [drop(decision, 1, MEMORY_LAPSE, 2)]);
    reply(
        &mut client,
        &mut prompt,
        [MAGICAL_HACK, MEMORY_LAPSE, METAMORPHOSE],
    );

    // The last reported gesture crosses into the right slot and comes back before release.
    tray.touch(&mut client, 614_992, Down, 609.5, 348.0);
    tray.moves(
        &mut client,
        &[
            (615_072, 612.0, 346.5),
            (615_089, 616.5, 346.5),
            (615_188, 685.5, 351.5),
        ],
    );
    assert_preview_above_shade(&mut client, 615_250);
    tray.moves(
        &mut client,
        &[(615_321, 774.0, 357.0), (615_573, 786.0, 357.5)],
    );
    let preview = card_x(&mut client, 615_606, METAMORPHOSE);
    assert!(
        preview < right - 100.0,
        "Metamorphose made room for the drop: x={preview}"
    );
    tray.moves(
        &mut client,
        &[(615_788, 670.5, 353.5), (615_971, 607.0, 349.0)],
    );
    tray.touch(&mut client, 615_972, Up, 609.0, 349.0);
    assert!(
        commands(&mut client).is_empty(),
        "the source slot is a no-op"
    );
    assert!((card_x(&mut client, 616_300, METAMORPHOSE) - right).abs() < 1.0);
    cancel_and_finish(&mut client, decision, tray, right);
}

fn cancel_and_finish(client: &mut Client, decision: DecisionId, tray: TrayCoordinates, right: f32) {
    tray.touch(client, 624_641, Down, 572.5, 343.5);
    tray.touch(client, 624_706, Up, 572.5, 343.5);
    tray.touch(client, 625_874, Down, 773.0, 349.0);
    tray.moves(client, &[(625_887, 765.5, 343.0), (626_170, 475.5, 356.5)]);
    tray.touch(client, 626_272, Cancel, 476.0, 361.0);
    assert!((card_x(client, 626_600, METAMORPHOSE) - right).abs() < 1.0);
    assert!(
        commands(client).is_empty(),
        "the tap and cancellation made no edits"
    );
    assert_no_text_entry(client);

    let frame = client.frame(626_700 * MS);
    let done = centre(frame, find(frame, Role::Button, "Done"));
    touch(client, 626_701, Down, done.x, done.y);
    touch(client, 626_760, Up, done.x, done.y);
    assert_eq!(
        commands(client),
        [ClickRequest {
            decision,
            revision: 2,
            click: Click::Button {
                button: ButtonId::Confirm
            },
        }]
    );
    assert_no_text_entry(client);
}

#[test]
fn opening_the_report_description_requests_native_text_entry() {
    let (mut client, _, _) = captured_order();
    client.frame(1000 * MS);
    client.handle(Input::Device(DeviceInput::Key(Key {
        code: KeyCode::B,
        phase: KeyPhase::Down,
        modifiers: Modifiers {
            command: true,
            ..Modifiers::default()
        },
    })));
    for at_ms in (1070..1500).step_by(16) {
        client.frame(at_ms * MS);
    }
    assert!(
        !std::iter::from_fn(|| client.next_request())
            .any(|request| matches!(request, Request::BeginTextEntry { .. }))
    );
    // Choosing the capture region opens and focuses the report's description.
    touch(&mut client, 1500, Down, 589.0, 340.0);
    touch(&mut client, 1560, Up, 589.0, 340.0);
    let frame = client.frame(1900 * MS);
    let index = find(frame, Role::Field, "description");
    assert!(frame.resolved[index].state.has(StateBits::FOCUSED));
    assert!(
        std::iter::from_fn(|| client.next_request())
            .any(|request| matches!(request, Request::BeginTextEntry { .. }))
    );
}
