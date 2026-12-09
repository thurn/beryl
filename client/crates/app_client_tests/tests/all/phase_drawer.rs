//! The phone's phase drawer, through the same touch input the host sends.

use app_client::Input;
use glam::Vec2;
use kit_frame::frame::Role;
use kit_ui::input::{Insets, PointerPhase, Size};
use vellum_protocol::protocol::Step;
use vellum_protocol::script::{Act, Fact};
use vellum_protocol::testing;

use super::flat_layer::{centre, deciding, find, prompt};
use super::hud::{has, stops_sent, tooltip_words};
use super::touch::{client_in, finger, inspected, tap};

const MS: u64 = 1_000_000;

#[test]
fn phase_drawer_names_the_step_and_consumes_outside_taps() {
    let Input::Update(mut update) = deciding(prompt("Pay {1}{U}")) else {
        unreachable!("a decision is sent in a game update");
    };
    update.view.turn.step = Step::PrecombatMain;

    let mut client = client_in(
        (*update).clone(),
        Size {
            width: 393.0,
            height: 852.0,
        },
        Insets::default(),
    );
    client.set_looking(true);
    let frame = client.frame(MS);
    let phase = centre(frame, find(frame, Role::Button, "Phase"));
    let card = centre(frame, find(frame, Role::Card, "Counterspell"));
    tap(&mut client, 0, phase);
    let frame = client.frame(2 * MS);
    assert!(has(frame, Role::Text, "First Main"));

    let mut now = check_icon_names(&mut client, 2 * MS);
    assert!(stops_sent(&mut client).is_empty());

    let frame = client.frame(now);
    let yours = centre(frame, find(frame, Role::Toggle, "Your draw"));
    let theirs = centre(frame, find(frame, Role::Toggle, "Opponent's draw"));
    client.handle(finger(0, PointerPhase::Down, yours));
    client.handle(finger(0, PointerPhase::Move, theirs));
    now += MS;
    let frame = client.frame(now);
    assert!(!has(frame, Role::Text, "tooltip Your draw"));
    assert!(!has(frame, Role::Text, "tooltip Opponent's draw"));
    client.handle(finger(0, PointerPhase::Up, theirs));
    assert!(stops_sent(&mut client).is_empty());

    tap(&mut client, 0, yours);
    now += MS;
    assert!(!has(client.frame(now), Role::Text, "tooltip Your draw"));
    tap(&mut client, 0, theirs);
    let sent = stops_sent(&mut client);
    assert_eq!(sent.len(), 2);
    assert!(sent[0].yours.has(Step::Draw.into()));
    assert!(sent[1].theirs.has(Step::Draw.into()));

    let turn = &mut update.view.turn;
    turn.step = Step::PostcombatMain;
    update.view.stops = sent[1];
    update.view.script = Some(testing::script(
        None,
        vec![vec![testing::step(Act::Set {
            fact: Fact::Turn {
                number: turn.number,
                own_number: turn.own_number,
                active: turn.active,
                step: turn.step,
            },
        })]],
        vec![testing::timing(0.0)],
    ));
    client.handle(Input::Update(update));
    client.frame(now + MS);
    now += 500 * MS;
    assert!(has(client.frame(now), Role::Text, "Second Main"));

    for outside in [Vec2::new(5.0, 400.0), card] {
        tap(&mut client, 0, outside);
        now += MS;
        let frame = client.frame(now);
        assert!(!has(frame, Role::Region, "Stops"));
        assert!(inspected(frame).is_none());
        assert_eq!(client.next_command(), None);

        tap(&mut client, 0, phase);
        now += MS;
        assert!(has(client.frame(now), Role::Text, "Second Main"));
    }
}
/// Checks the names under a resting finger. The report's story covers where
/// the tooltip is drawn, while this checks what it says and when it goes away.
fn check_icon_names(client: &mut app_client::Client, mut now: u64) -> u64 {
    for whose in ["Your", "Opponent's"] {
        for (name, title, role) in [
            ("untap", "Untap", Role::Icon),
            ("upkeep", "Upkeep", Role::Toggle),
            ("draw", "Draw", Role::Toggle),
            ("main 1", "First Main", Role::Toggle),
            ("beginning of combat", "Beginning of Combat", Role::Toggle),
            ("attackers", "Declare Attackers", Role::Toggle),
            ("blockers", "Declare Blockers", Role::Toggle),
            ("damage", "Combat Damage", Role::Toggle),
            ("end of combat", "End of Combat", Role::Toggle),
            ("main 2", "Second Main", Role::Toggle),
            ("end step", "End Step", Role::Toggle),
            ("cleanup", "Cleanup", Role::Icon),
        ] {
            let name = format!("{whose} {name}");
            let frame = client.frame(now);
            let at = centre(frame, find(frame, role, &name));
            client.handle(finger(0, PointerPhase::Down, at));
            let tip = format!("tooltip {name}");
            now += MS;
            let frame = client.frame(now);
            assert_eq!(tooltip_words(frame, find(frame, Role::Text, &tip)), title);
            client.handle(finger(0, PointerPhase::Cancel, at));
            now += MS;
            assert!(!has(client.frame(now), Role::Text, &tip));
        }
    }
    now
}
