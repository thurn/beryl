//! Pick-up mode (`Client` in `app_client/src/client/pickup.rs`): with focus on a card of a split
//! prompt's piles, Confirm picks the card up, a move takes it to another pile, and Confirm drops
//! it there with the same `Click::Drop` that dragging it there sends. Cancel puts it back and
//! sends nothing, and so does a change of the prompt while it is held.

use app_client::command::SessionCommand;
use app_client::{Client, Config, Input};
use glam::Vec2;
use kit_frame::frame::{Frame, Role, StateBits};
use kit_scene::hit::bounds;
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{
    Button, Insets, Modifiers, Nav, NavEvent, NavPhase, Pointer, PointerKind, PointerPhase, Size,
};
use vellum_messages::Msg;
use vellum_protocol::GameUpdate;
use vellum_protocol::prompt::{
    ButtonId, Click, ClickRequest, Lies, Marked, Pile, PlaceName, PromptButton, Purpose, ShapeBody,
};
use vellum_protocol::protocol::{
    DecisionId, DecisionView, Facing, Kind, ObjectId, PlayerView, SessionId, Side, Status, ZoneName,
};
use vellum_protocol::script::{Mark, Subject};
use vellum_protocol::testing::{self, ScriptBuilder, ViewBuilder};

/// A millisecond, in the nanoseconds `Client::frame` takes.
pub(super) const MS: u64 = 1_000_000;

/// When the table has settled under the prompt.
pub(super) const SETTLED: u64 = 10_000 * MS;

/// A scry 3 split between a "Bottom" pile holding the Island and a "Top" pile holding the
/// Plains and the Swamp, both open, with every card eligible: the view and the Island's slot.
fn scry_view(revision: u32) -> (ViewBuilder, PlayerView, ObjectId) {
    let mut builder = ViewBuilder::new();
    builder.script(ScriptBuilder::reset().build());
    let names = ["Island", "Plains", "Swamp"];
    let cards = names.map(|name| builder.card(ZoneName::Library, Side::YOU, name).slot);
    let mut view = builder.build();
    for object in &mut view.objects {
        if let Some(at) = cards.iter().position(|&slot| slot == object.slot) {
            object.facing = Facing::Up;
            object.name = Some(names[at].to_owned());
        }
    }
    let mut prompt = testing::prompt(
        Purpose::Arrange,
        "Scry 3",
        vec![PromptButton {
            id: ButtonId::Confirm,
            label: Msg::literal("Done"),
            caption: Msg::default(),
            enabled: true,
            primary: true,
            kind: vellum_protocol::prompt::ButtonKind::Other,
        }],
        ShapeBody::Split {
            piles: vec![
                Pile {
                    label: Msg::literal("Bottom"),
                    place: Some(PlaceName::Bottom),
                    cards: vec![cards[0]],
                    exactly: None,
                    closed: false,
                },
                Pile {
                    label: Msg::literal("Top"),
                    place: Some(PlaceName::Top),
                    cards: cards[1..].to_vec(),
                    exactly: None,
                    closed: false,
                },
            ],
        },
    );
    prompt.revision = revision;
    prompt.words.confirm = Msg::literal("Done");
    prompt.words.piles = [Msg::literal("Bottom"), Msg::literal("Top")];
    prompt.count = Some(3);
    prompt.from = Some(Lies {
        player: Side::YOU,
        zone: ZoneName::Library,
    });
    prompt.marks = (cards.iter())
        .map(|&slot| Marked {
            on: Subject::Object { slot },
            mark: Mark::Eligible,
        })
        .collect();
    view.status = Status::Deciding {
        decision: DecisionView {
            id: DecisionId {
                session: SessionId(1),
                seq: 1,
            },
            kind: Kind::ChooseObject,
            candidates: Vec::new(),
            resolving: None,
            prompt: Box::new(prompt),
            pass_to: None,
            pass_on: None,
            source: None,
            acting_for: None,
            combos: Vec::new(),
            halt: false,
            cancellable: false,
            undo: 0,
            undo_depth: 0,
            refused: Vec::new(),
        },
    };
    (builder, view, cards[0])
}

fn update(view: PlayerView) -> Input {
    Input::Update(Box::new(GameUpdate {
        session: SessionId(1),
        view,
    }))
}

/// A client drawing the scry prompt, settled: the client and the Island's slot.
pub(super) fn at_scry() -> (Client, ObjectId) {
    let (builder, view, island) = scry_view(2);
    let mut client = Client::new(
        crate::test_data::data(),
        Config {
            elements: 2048,
            draws: 2048,
            name_bytes: 65_536,
        },
    );
    client.handle(Input::Device(DeviceInput::Surface {
        size: Size {
            width: 1440.0,
            height: 900.0,
        },
        scale: 1.0,
        safe_area: Insets::default(),
    }));
    client.handle(Input::Update(Box::new(builder.update())));
    client.frame(0);
    client.handle(update(view));
    client.frame(MS);
    client.frame(5_000 * MS);
    client.frame(SETTLED);
    (client, island)
}

fn card(frame: &Frame, slot: ObjectId) -> &kit_frame::frame::Resolved {
    (frame.resolved.iter())
        .find(|element| element.role == Role::Card && element.id.0 == u32::from(slot.0))
        .expect("the card is drawn")
}

pub(super) fn held(client: &mut Client, now: u64, slot: ObjectId) -> bool {
    card(client.frame(now), slot).state.has(StateBits::HELD)
}

pub(super) fn nav(client: &mut Client, action: Nav) {
    for phase in [NavPhase::Down, NavPhase::Up] {
        client.handle(Input::Device(DeviceInput::Nav(NavEvent { action, phase })));
    }
}

/// Focuses the card in `slot`, with the highlight shown, as the move keys would.
pub(super) fn focus(client: &mut Client, slot: ObjectId) {
    let element = *card(client.frame(SETTLED + MS), slot);
    client.set_focus(element.id, element.place);
    client.show_focus();
}

pub(super) fn clicks(client: &mut Client) -> Vec<Click> {
    std::iter::from_fn(|| client.next_command())
        .map(|command| match command {
            SessionCommand::Click(ClickRequest { click, .. }) => click,
            other => panic!("only clicks are sent, not {other:?}"),
        })
        .collect()
}

/// The click dragging the card in `slot` to the right end of the "Top" box sends.
fn dragged_to_top(slot: ObjectId) -> Vec<Click> {
    let (mut client, _) = at_scry();
    let frame = client.frame(SETTLED + MS);
    let top = (frame.resolved.iter())
        .find(|element| element.role == Role::Region && frame.name(element.name) == "Top")
        .map(bounds)
        .expect("the Top box is drawn");
    let rect = bounds(card(frame, slot));
    let start = Vec2::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
    let end = Vec2::new(top.x + top.width - 4.0, top.y + top.height / 2.0);
    for (phase, position) in [
        (PointerPhase::Down, start),
        (PointerPhase::Move, start + Vec2::new(30.0, 2.0)),
        (PointerPhase::Move, end),
        (PointerPhase::Up, end),
    ] {
        client.handle(Input::Device(DeviceInput::Pointer(Pointer {
            id: 0,
            kind: PointerKind::Mouse,
            phase,
            position,
            button: Button::Primary,
            wheel: Vec2::ZERO,
            modifiers: Modifiers::default(),
        })));
    }
    client.frame(SETTLED + 2 * MS);
    clicks(&mut client)
}

#[test]
fn a_card_picked_up_moved_and_put_down_drops_as_a_drag_does() {
    let (mut client, island) = at_scry();
    focus(&mut client, island);
    nav(&mut client, Nav::Confirm);
    assert!(
        held(&mut client, SETTLED + 2 * MS, island),
        "Confirm lifts the Island as a drag does"
    );
    assert_eq!(clicks(&mut client), [], "picking up sends nothing");
    nav(&mut client, Nav::Right);
    nav(&mut client, Nav::Confirm);
    client.frame(SETTLED + 3 * MS);
    let sent = clicks(&mut client);
    let expected = Click::Drop {
        on: Subject::Object { slot: island },
        pile: 1,
        at: 2,
    };
    assert_eq!(sent, [expected], "put down at the end of Top");
    assert_eq!(sent, dragged_to_top(island), "the same click as the drag");
    assert!(!held(&mut client, SETTLED + 4 * MS, island));
}

#[test]
fn cancel_puts_a_picked_up_card_back_and_sends_nothing() {
    let (mut client, island) = at_scry();
    focus(&mut client, island);
    nav(&mut client, Nav::Confirm);
    nav(&mut client, Nav::Right);
    assert!(held(&mut client, SETTLED + 2 * MS, island));
    nav(&mut client, Nav::Cancel);
    assert!(
        !held(&mut client, SETTLED + 3 * MS, island),
        "Cancel puts the Island back"
    );
    assert_eq!(clicks(&mut client), [], "Cancel sends nothing");
}

#[test]
fn a_prompt_that_changes_puts_a_picked_up_card_back() {
    let (mut client, island) = at_scry();
    focus(&mut client, island);
    nav(&mut client, Nav::Confirm);
    nav(&mut client, Nav::Right);
    assert!(held(&mut client, SETTLED + 2 * MS, island));
    let (_, view, _) = scry_view(3);
    client.handle(update(view));
    assert!(
        !held(&mut client, SETTLED + 3 * MS, island),
        "the new revision puts the Island back"
    );
    // A Confirm now is not a drop of the card that was held.
    nav(&mut client, Nav::Confirm);
    client.frame(SETTLED + 4 * MS);
    assert!(
        !(clicks(&mut client).iter()).any(|click| matches!(click, Click::Drop { .. })),
        "nothing is dropped"
    );
}

/// A client drawing a fan split ("Choose two" between Hand and Bottom), settled: the client
/// and the Island's slot.
fn at_fan_split() -> (Client, ObjectId) {
    let mut builder = ViewBuilder::new();
    builder.script(ScriptBuilder::reset().build());
    let names = ["Island", "Plains", "Swamp"];
    let cards = names.map(|name| builder.card(ZoneName::Library, Side::YOU, name).slot);
    let mut view = builder.build();
    for object in &mut view.objects {
        if let Some(at) = cards.iter().position(|&slot| slot == object.slot) {
            object.facing = Facing::Up;
            object.name = Some(names[at].to_owned());
        }
    }
    let mut prompt = testing::prompt(
        Purpose::Look,
        "Choose two",
        vec![PromptButton {
            id: ButtonId::Confirm,
            label: Msg::literal("Done"),
            caption: Msg::default(),
            enabled: false,
            primary: true,
            kind: vellum_protocol::prompt::ButtonKind::Other,
        }],
        ShapeBody::Split {
            piles: vec![
                Pile {
                    label: Msg::literal("Hand"),
                    place: Some(PlaceName::Hand),
                    cards: Vec::new(),
                    exactly: Some(2),
                    closed: false,
                },
                Pile {
                    label: Msg::literal("Bottom"),
                    place: Some(PlaceName::Bottom),
                    cards: cards.to_vec(),
                    exactly: None,
                    closed: false,
                },
            ],
        },
    );
    prompt.revision = 2;
    prompt.words.confirm = Msg::literal("Done");
    prompt.words.piles = [Msg::literal("Hand"), Msg::literal("Bottom")];
    prompt.count = Some(3);
    prompt.from = Some(Lies {
        player: Side::YOU,
        zone: ZoneName::Library,
    });
    prompt.marks = (cards.iter())
        .map(|&slot| Marked {
            on: Subject::Object { slot },
            mark: Mark::Eligible,
        })
        .collect();
    view.status = Status::Deciding {
        decision: DecisionView {
            id: DecisionId {
                session: SessionId(1),
                seq: 1,
            },
            kind: Kind::ChooseObject,
            candidates: Vec::new(),
            resolving: None,
            prompt: Box::new(prompt),
            pass_to: None,
            pass_on: None,
            source: None,
            acting_for: None,
            combos: Vec::new(),
            halt: false,
            cancellable: false,
            undo: 0,
            undo_depth: 0,
            refused: Vec::new(),
        },
    };
    let mut client = Client::new(
        crate::test_data::data(),
        Config {
            elements: 2048,
            draws: 2048,
            name_bytes: 65_536,
        },
    );
    client.handle(Input::Device(DeviceInput::Surface {
        size: Size {
            width: 1440.0,
            height: 900.0,
        },
        scale: 1.0,
        safe_area: Insets::default(),
    }));
    client.handle(Input::Update(Box::new(builder.update())));
    client.frame(0);
    client.handle(update(view));
    client.frame(MS);
    client.frame(5_000 * MS);
    client.frame(SETTLED);
    (client, cards[0])
}

#[test]
fn confirm_on_a_fan_split_clicks_instead_of_picking_up() {
    let (mut client, island) = at_fan_split();
    focus(&mut client, island);
    nav(&mut client, Nav::Confirm);
    assert!(
        !held(&mut client, SETTLED + 2 * MS, island),
        "Confirm does not pick up a card in a fan split"
    );
    assert_eq!(
        clicks(&mut client),
        [Click::On {
            on: Subject::Object { slot: island },
        }],
        "Confirm clicks the card so it moves to the other pile"
    );
}
