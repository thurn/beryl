//! A ticket the hub files for a fault that upkeep can see clear waits out its settle window
//! before `POST /next` offers it, so upkeep can close it first if the fault ends by itself. A
//! priority 0 report is offered at once.

use serde_json::Value;

use ignite_core::protocol::tickets::{TicketFields, TicketType};

use super::tests::{at, free, open, post, register};
use crate::upkeep::filing::{self, Filing, SETTLE_SECONDS, UPKEEP};
use crate::upkeep::signature::Signature;

/// A released report that machine `machine` has stopped reporting.
fn unreachable(machine: &str, priority: u8) -> Filing {
    Filing {
        signature: Signature::of_subject(machine, "unreachable"),
        evidence: format!("{machine}@1"),
        fields: TicketFields {
            title: Some(format!("Machine {machine} has stopped reporting")),
            body: Some(format!("Machine {machine} has not reported.")),
            ticket_type: Some(TicketType::Bug),
            priority: Some(priority),
            ..TicketFields::default()
        },
        deps: Vec::new(),
        released: true,
        person: false,
    }
}

#[test]
fn a_fault_upkeep_can_see_clear_is_offered_only_after_its_settle_window() {
    let mut conn = open();
    register(&mut conn);
    let id = filing::file(&mut conn, UPKEEP, &unreachable("m-2", 1), at(1.0))
        .unwrap()
        .ticket;
    let ask = free("m-1", &["local_a"]);
    assert_eq!(post(&mut conn, "/next", &ask, at(60.0)).1, Value::Null);
    assert_eq!(
        post(&mut conn, "/next", &ask, at(SETTLE_SECONDS - 60.0)).1,
        Value::Null
    );
    let (_, offered) = post(&mut conn, "/next", &ask, at(SETTLE_SECONDS + 60.0));
    assert_eq!(offered["ticket"], id.as_str(), "{offered}");
}

#[test]
fn a_priority_0_report_is_offered_at_once() {
    let mut conn = open();
    register(&mut conn);
    let id = filing::file(&mut conn, UPKEEP, &unreachable("m-2", 0), at(1.0))
        .unwrap()
        .ticket;
    let (_, offered) = post(&mut conn, "/next", &free("m-1", &["local_a"]), at(60.0));
    assert_eq!(offered["ticket"], id.as_str(), "{offered}");
}
