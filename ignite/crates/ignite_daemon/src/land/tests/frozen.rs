//! An emergency declared while a landing's gate runs refuses its push, and the landing after
//! the emergency lands without running the gate again.

use ignite_core::ids::{MachineId, SessionId, TicketId};
use ignite_core::protocol::client::Exit;
use ignite_core::protocol::emergency::{Allowance, EmergencyChange, EmergencyScope};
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
