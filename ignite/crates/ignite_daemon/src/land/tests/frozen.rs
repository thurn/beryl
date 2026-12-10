//! An emergency declared while a landing's gate runs refuses its push, and the landing after
//! the emergency lands without running the gate again. A landing that cannot learn whether an
//! emergency is in force does not push either.

use std::sync::atomic::Ordering;

use ignite_core::config::LandMode;
use ignite_core::ids::{MachineId, SessionId, TicketId};
use ignite_core::protocol::client::Exit;
use ignite_core::protocol::emergency::{Allowance, EmergencyChange, EmergencyScope, HeardFrom};
use ignite_core::traits::Hub;

use super::world;

fn declare(hub: &dyn Hub, allowed: Option<&str>) {
    let session = SessionId::new("local_ic").unwrap();
    hub.emergency(&EmergencyChange::Declare {
        ticket: TicketId::new("i.1").unwrap(),
        session: session.clone(),
        machine: MachineId::new("m-2").unwrap(),
        scope: EmergencyScope::Landings,
    })
    .unwrap();
    if let Some(ticket) = allowed {
        hub.emergency(&EmergencyChange::Allow {
            session,
            allowance: Allowance {
                ticket: TicketId::new(ticket).unwrap(),
                verb: Some("land".to_owned()),
            },
        })
        .unwrap();
    }
}

#[test]
fn a_landing_refused_at_the_lease_keeps_its_results_and_lands_after_the_emergency() {
    let world = world();
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "a by t.1")]);
    let hub = world.hub.clone();
    // The emergency is declared while the gate runs, after `ignite land` started.
    world.queue_hook(move || declare(hub.as_ref(), None));

    let refused = world.land_as("tree-01", "local_a");
    assert_eq!(refused.exit, Exit::Paused, "{}", refused.text);
    assert!(refused.text.contains("i.1"), "{}", refused.text);
    assert!(refused.text.contains("kept"), "{}", refused.text);
    assert!(world.git.pushes().is_empty());
    assert!(world.landings().is_empty());
    assert_eq!(world.hub.holder("staging"), None);
    let gated = world.gate.passes.lock().unwrap().clone();
    assert_eq!(gated.len(), 1);
    assert!(!gated[0].is_empty(), "the first gate ran its checks");

    // While the emergency lasts, a new attempt is refused before it runs a gate.
    let again = world.land_as("tree-01", "local_a");
    assert_eq!(again.exit, Exit::Paused, "{}", again.text);
    assert!(!again.text.contains("kept"), "{}", again.text);
    assert_eq!(world.gate.passes.lock().unwrap().len(), 1);

    world
        .hub
        .emergency(&EmergencyChange::End {
            session: Some(SessionId::new("local_ic").unwrap()),
            ticket: None,
        })
        .unwrap();
    let landed = world.land_as("tree-01", "local_a");
    assert_eq!(landed.exit, Exit::Success, "{}", landed.text);
    assert_eq!(world.git.pushes().len(), 1);
    let passes = world.gate.passes.lock().unwrap().clone();
    assert!(
        passes[1..].iter().all(Vec::is_empty),
        "the landing after the emergency ran no check again: {passes:?}"
    );
}

#[test]
fn a_ticket_the_emergency_allows_lands_through_it() {
    let world = world();
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "a by t.1")]);
    let hub = world.hub.clone();
    world.queue_hook(move || declare(hub.as_ref(), Some("t.1")));
    let landed = world.land_as("tree-01", "local_a");
    assert_eq!(landed.exit, Exit::Success, "{}", landed.text);
    assert_eq!(world.git.pushes().len(), 1);
}

/// A landing that cannot ask the hub about an emergency, on a machine that has never heard of
/// one from the hub, does not push. A cloud session hears no heartbeat, so before this its
/// landing went ahead as if no emergency were in force whenever the hub did not answer.
#[test]
fn a_landing_that_cannot_ask_the_hub_and_never_heard_a_heartbeat_does_not_push() {
    let world = world();
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "a by t.1")]);
    world.hub.emergency_down.store(true, Ordering::SeqCst);
    let refused = world.land_as("tree-01", "local_a");
    assert_eq!(refused.exit, Exit::Unreachable, "{}", refused.text);
    assert!(
        refused
            .text
            .contains("the hub did not say whether an emergency is in force"),
        "{}",
        refused.text
    );
    assert!(world.git.pushes().is_empty());

    world.hub.emergency_down.store(false, Ordering::SeqCst);
    let landed = world.land_as("tree-01", "local_a");
    assert_eq!(landed.exit, Exit::Success, "{}", landed.text);
    // The landing's output and the work it sends the hub both say what the check heard.
    assert!(
        landed
            .text
            .contains("emergency none in force at the push, said the hub"),
        "{}",
        landed.text
    );
    let heard = world.landings()[0].work.emergency_heard.clone().unwrap();
    assert_eq!(heard.from, HeardFrom::Hub);
    assert_eq!(heard.emergency, None);
}

/// A landing that an emergency allows records the emergency it heard.
#[test]
fn an_allowed_landing_records_the_emergency_it_landed_through() {
    let world = world();
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "a by t.1")]);
    declare(world.hub.as_ref(), Some("t.1"));
    let landed = world.land_as("tree-01", "local_a");
    assert_eq!(landed.exit, Exit::Success, "{}", landed.text);
    let heard = world.landings()[0].work.emergency_heard.clone().unwrap();
    assert_eq!(heard.emergency.unwrap().ticket.as_str(), "i.1");
}

/// Landing by verdict asks about an emergency at its push as a checked landing does. Before
/// it did, three cloud landings by verdict reached `staging` through a landings-only emergency.
#[test]
fn a_landing_by_verdict_is_refused_at_the_push_and_at_the_start() {
    let mut world = world();
    world.ctx.config.land.mode = LandMode::Verdict;
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "a by t.1")]);
    let hub = world.hub.clone();
    world.queue_hook(move || declare(hub.as_ref(), None));
    let refused = world.land_as("tree-01", "local_a");
    assert_eq!(refused.exit, Exit::Paused, "{}", refused.text);
    assert!(refused.text.contains("kept"), "{}", refused.text);
    assert!(world.git.pushes().is_empty());

    let again = world.land_as("tree-01", "local_a");
    assert_eq!(again.exit, Exit::Paused, "{}", again.text);
    assert!(!again.text.contains("kept"), "{}", again.text);
    assert!(world.git.pushes().is_empty());
}

/// During the landings freeze of 2026-12-10, two cloud sessions whose work was finished took
/// the first choice of the refusal's `next` line, `ignite wait emergency`, and each kept one of
/// the cloud's two session slots for an hour or more. A cloud session's refusal now names only
/// a release held until the freeze ends. A fleet machine's still offers both.
#[test]
fn a_freeze_refusal_tells_a_cloud_session_to_release_and_a_fleet_machine_either() {
    let next = |machine: &str| {
        let mut world = world();
        world.ctx.machine = MachineId::new(machine).unwrap();
        world.hold("tree-01", "t.1", "local_a", &[("a.txt", "a by t.1")]);
        declare(world.hub.as_ref(), None);
        let refused = world.land_as("tree-01", "local_a");
        assert_eq!(refused.exit, Exit::Paused, "{}", refused.text);
        assert!(world.git.pushes().is_empty());
        refused
            .text
            .lines()
            .find(|line| line.starts_with("next "))
            .unwrap_or_else(|| panic!("no next line: {}", refused.text))
            .to_owned()
    };
    let cloud = next("cloud-cse_01AbCdEfGhIjKlMnOpQrStUv");
    assert!(
        cloud.contains("ignite release --hold-until freeze"),
        "{cloud}"
    );
    assert!(!cloud.contains("ignite wait emergency"), "{cloud}");
    let fleet = next("m-1");
    assert!(fleet.contains("ignite wait emergency"), "{fleet}");
    assert!(fleet.contains("ignite release"), "{fleet}");
}
