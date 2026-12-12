//! The combo shortcut buttons at a priority (`DecisionView::combos`): one that runs until the
//! game is won starts at its press, and one that runs a chosen number of times first asks how
//! many times with the number prompt's stepper.

use app_client::Client;
use app_client::command::SessionCommand;
use kit_frame::frame::Role;
use kit_ui::input::PointerPhase;
use vellum_protocol::ipc::ComboRequest;
use vellum_protocol::prompt::{ButtonId, Purpose};
use vellum_protocol::protocol::{ComboOffer, ComboRun, Kind, Status};
use vellum_protocol::testing;

use super::flat_layer::{centre, client, deciding, decision, find, pointer, prompt_button};

/// A millisecond, in the nanoseconds `Client::frame` takes.
const MS: u64 = 1_000_000;

/// A client at a priority that offers a combo that wins and one that runs a number of times.
fn offering() -> Client {
    let prompt = testing::prompt(
        Purpose::Priority,
        "",
        vec![prompt_button(ButtonId::Decline, "Pass", true)],
        testing::one_pick(),
    );
    let mut input = deciding(prompt);
    let app_client::Input::Update(update) = &mut input else {
        unreachable!("deciding is a view update");
    };
    let Status::Deciding { decision } = &mut update.view.status else {
        unreachable!("the view has a decision");
    };
    decision.kind = Kind::Priority;
    decision.cancellable = false;
    decision.combos = vec![
        ComboOffer {
            offer: 0,
            card: "Exquisite Blood".to_owned(),
            outcome: ComboRun::Win,
        },
        ComboOffer {
            offer: 1,
            card: "Kiki-Jiki, Mirror Breaker".to_owned(),
            outcome: ComboRun::Times {
                default: 1000,
                max: 1_000_000,
            },
        },
    ];
    let mut client = client();
    client.handle(input);
    client
}

/// Presses the button named `name` in a settled frame drawn `at` milliseconds in.
fn press(client: &mut Client, at: u64, name: &str) {
    let frame = client.frame(at * MS);
    let point = centre(frame, find(frame, Role::Button, name));
    client.handle(pointer(PointerPhase::Down, point));
    client.handle(pointer(PointerPhase::Up, point));
}

#[test]
fn a_combo_that_wins_starts_at_its_press() {
    let mut client = offering();
    press(&mut client, 2_000, "Combo: Exquisite Blood");
    assert_eq!(
        client.next_command(),
        Some(SessionCommand::Combo(ComboRequest {
            decision: decision(),
            offer: 0,
            count: 0,
        }))
    );
}

#[test]
fn a_combo_of_some_times_asks_how_many_and_sends_the_count() {
    let mut client = offering();
    press(&mut client, 2_000, "Combo: Kiki-Jiki, Mirror Breaker");
    assert_eq!(client.next_command(), None, "the count is asked first");
    press(&mut client, 4_000, "More");
    assert_eq!(client.next_command(), None, "a step changes the count here");
    press(&mut client, 6_000, "Done");
    assert_eq!(
        client.next_command(),
        Some(SessionCommand::Combo(ComboRequest {
            decision: decision(),
            offer: 1,
            count: 1001,
        }))
    );
}

#[test]
fn cancelling_the_count_goes_back_to_the_priority() {
    let mut client = offering();
    press(&mut client, 2_000, "Combo: Kiki-Jiki, Mirror Breaker");
    press(&mut client, 4_000, "Cancel");
    assert_eq!(
        client.next_command(),
        None,
        "the session never saw the count"
    );
    press(&mut client, 6_000, "Combo: Exquisite Blood");
    assert!(matches!(
        client.next_command(),
        Some(SessionCommand::Combo(ComboRequest { offer: 0, .. }))
    ));
}
