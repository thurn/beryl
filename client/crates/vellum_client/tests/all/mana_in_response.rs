//! Touches at the reported iPad priority decision go through `Client` and the game session.
//! The generic interface checks can reach a land and read its bounds. They cannot check that
//! touching it activates a legal mana ability and puts the resulting mana in the pool.

use app_client::command::{Reply, SessionCommand};
use app_client::driver::Recording;
use app_client::{Client, Config, Input};
use glam::Vec2;
use kit_frame::frame::Role;
use kit_ui::input::{
    Button, Input as DeviceInput, Insets, Modifiers, Pointer, PointerKind, PointerPhase, Size,
};
use vellum_cards::CARDS;
use vellum_protocol::GameUpdate;
use vellum_protocol::ipc::FixtureMessage;
use vellum_protocol::prompt::{ButtonId, Click, ClickReply};
use vellum_protocol::protocol::{
    GameEvent, ManaPool, ObjectId, PlayerView, Side, StackItem, Status, Step, TargetRef, ZoneName,
};
use vellum_protocol::script::Subject;
use vellum_session::{Game, SessionId, card_records, migrate};

struct GameOnTablet {
    client: Client,
    game: Game,
    view: PlayerView,
    now: u64,
}

impl GameOnTablet {
    fn at_priority() -> Self {
        let capture = include_str!("../data/mana_in_response.json");
        let replay = migrate::to_current(serde_json::from_str(capture).unwrap(), &CARDS).unwrap();
        let (game, view) = Game::from_replay(&CARDS, &replay, SessionId(2)).unwrap();
        assert_eq!(view.turn.number, 5);
        assert_eq!(view.turn.active, Side::OPPONENT);
        assert_eq!(view.turn.step, Step::PostcombatMain);
        assert!(matches!(view.status, Status::Deciding { .. }));
        assert_eq!(view.stack.len(), 1);
        assert!(matches!(&view.stack[0], StackItem::Spell { targets, .. }
            if targets == &[TargetRef::Object { slot: ObjectId(20) }]));
        assert!(view.objects.iter().any(|object| {
            object.name.as_deref() == Some("Metamorphose") && object.zone == ZoneName::Stack
        }));

        let mut client = Client::new(
            crate::test_data::data(),
            Config {
                elements: 2048,
                draws: 4096,
                name_bytes: 65_536,
            },
        );
        client.handle(Input::Device(DeviceInput::Surface {
            size: Size {
                width: 1180.0,
                height: 820.0,
            },
            scale: 2.0,
            safe_area: Insets {
                bottom: 25.0,
                ..Insets::default()
            },
        }));
        let update = FixtureMessage::game_update(&GameUpdate {
            session: game.session(),
            view: view.clone(),
        });
        let records = card_records::fixture_message(&[update], &CARDS);
        client.handle(Input::Cards(Box::new(
            Recording(vec![records]).card_records().unwrap().unwrap(),
        )));
        let mut tablet = Self {
            client,
            game,
            view,
            now: 0,
        };
        tablet.show();
        tablet
    }

    fn show(&mut self) {
        self.client.handle(Input::Update(Box::new(GameUpdate {
            session: self.game.session(),
            view: self.view.clone(),
        })));
        // Give the script and prompt enough time to settle on the explicit test clock.
        for _ in 0..125 {
            self.now += 16_000_000;
            self.client.frame(self.now);
        }
    }

    fn touch(&mut self, role: Role, name: &str, slot: Option<u16>, kind: PointerKind) {
        let frame = self.client.frame(self.now);
        let element = frame
            .resolved
            .iter()
            .find(|element| {
                element.role == role
                    && frame.name(element.name) == name
                    && slot.is_none_or(|slot| element.id.0 == u32::from(slot))
            })
            .unwrap_or_else(|| panic!("{name} is visible"));
        let [bottom_left, bottom_right, top_right, top_left] = element.corners;
        let across = if role == Role::Card && name == "Memory Lapse" {
            0.15
        } else {
            0.5
        };
        let position = bottom_left
            .midpoint(top_left)
            .lerp(bottom_right.midpoint(top_right), across);
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            self.client
                .handle(Input::Device(DeviceInput::Pointer(Pointer {
                    id: u8::from(kind == PointerKind::Touch),
                    kind,
                    phase,
                    position,
                    button: Button::Primary,
                    wheel: Vec2::ZERO,
                    modifiers: Modifiers::default(),
                })));
        }
    }

    fn answer(&mut self) -> Click {
        let request = self.next_click().expect("a click on the open decision");
        let reply = self.game.click(request).unwrap();
        assert_eq!(reply, ClickReply::Answered);
        self.client.handle(Input::Reply(Reply::Click(Ok(reply))));
        request.click
    }

    fn next_click(&mut self) -> Option<vellum_protocol::prompt::ClickRequest> {
        std::iter::from_fn(|| self.client.next_command()).find_map(|command| match command {
            SessionCommand::Click(request) => Some(request),
            _ => None,
        })
    }

    fn until(&mut self, condition: impl Fn(&PlayerView) -> bool) {
        while let Some(view) = self.game.next_view() {
            self.view = view;
            self.show();
            if condition(&self.view) {
                return;
            }
        }
        panic!("the game did not reach the expected view");
    }

    fn tapped(&self, slot: u16) -> bool {
        self.view
            .objects
            .iter()
            .find(|object| object.slot.0 == slot)
            .unwrap()
            .tapped
    }

    fn float(&mut self, land: &str, slot: u16, kind: PointerKind) {
        assert!(!self.tapped(slot));
        let stack = self.view.stack.clone();
        self.touch(Role::Card, land, Some(slot), kind);
        self.answer();
        self.until(|view| matches!(view.status, Status::Deciding { .. }));
        assert!(self.tapped(slot));
        assert_eq!(self.view.stack, stack);
    }

    fn cast_memory_lapse(&mut self) {
        // The fan leaves the left side of each card available even when its middle is covered.
        self.touch(Role::Card, "Memory Lapse", Some(30), PointerKind::Touch);
        assert_eq!(
            self.answer(),
            Click::On {
                on: Subject::Object { slot: ObjectId(30) }
            }
        );
        // The only legal target and the default payment are chosen automatically. The spell
        // can finish resolving before the session sends another view, which carries its cast.
        self.until(|view| {
            view.events.iter().any(|event| {
                matches!(event, GameEvent::Cast {
                    controller: Side::YOU,
                    item: StackItem::Spell { targets, .. },
                    ..
                } if targets == &[TargetRef::Object { slot: ObjectId(271) }])
            })
        });
        assert!(self.tapped(20));
        assert!(self.tapped(45));
        assert_eq!(self.view.players.you().mana, ManaPool::default());
    }
}

#[test]
fn touch_can_float_mana_in_response_and_spend_it() {
    let mut tablet = GameOnTablet::at_priority();
    tablet.float("Island", 20, PointerKind::Touch);
    assert_eq!(tablet.view.players.you().mana.blue, 1);
    tablet.float("Haunted Fengraf", 45, PointerKind::Touch);
    assert_eq!(tablet.view.players.you().mana.colorless, 1);
    tablet.cast_memory_lapse();
}

#[test]
fn mana_at_priority_keeps_mouse_clicks_pass_and_automatic_payment() {
    let mut tablet = GameOnTablet::at_priority();
    tablet.float("Island", 20, PointerKind::Mouse);
    assert_eq!(tablet.view.players.you().mana.blue, 1);
    tablet.touch(Role::Card, "Island", Some(20), PointerKind::Touch);
    assert!(
        tablet.next_click().is_none(),
        "the tapped Island cannot be used again"
    );
    // The desktop click also dismisses an inspector opened by the previous touch.
    tablet.touch(Role::Button, "Resolve", None, PointerKind::Mouse);
    assert_eq!(
        tablet.answer(),
        Click::Button {
            button: ButtonId::Decline
        }
    );
    tablet.until(|view| view.stack.is_empty());

    GameOnTablet::at_priority().cast_memory_lapse();
}
