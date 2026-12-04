//! Every incident gets a postmortem. When a batch creates a ticket labelled `incident`, the same
//! batch creates a P1 postmortem ticket that waits on it, so the postmortem cannot be forgotten
//! once the incident is over.
//!
//! The operator's rule was that every incident commander session ends by filing a postmortem.
//! Left to the commander, it was sometimes not filed: the incident of 2026-12-04, during which
//! `master` stalled for over 18 hours, got its postmortem only because someone filed it by hand.
//!
//! The postmortem is filed only when the incident ticket is created. Reopening an incident files
//! nothing, and a create that a `request_key` answers with an earlier ticket files nothing
//! either, since no ticket was created. The postmortem carries the incident label so its worker
//! can use emergency powers if the cause comes back, and [`POSTMORTEM_OF_KEY`] in its metadata
//! keeps it from filing a postmortem of its own.

use std::collections::BTreeMap;

use serde_json::Value;

use ignite_core::protocol::tickets::{
    Dependency, EdgeKind, INCIDENT_LABEL, Status, TicketFields, TicketType,
};

/// The ticket metadata key that marks a postmortem and names the incident ticket it is for.
pub const POSTMORTEM_OF_KEY: &str = "ignite_postmortem_of";

/// Whether a ticket created with `fields` is an incident that needs a postmortem: it has the
/// incident label and is not itself a postmortem.
pub(super) fn needed(fields: &TicketFields) -> bool {
    let incident = fields
        .labels
        .as_deref()
        .unwrap_or_default()
        .iter()
        .any(|label| label == INCIDENT_LABEL);
    let postmortem = fields
        .metadata
        .as_ref()
        .is_some_and(|meta| meta.contains_key(POSTMORTEM_OF_KEY));
    incident && !postmortem
}

/// The fields and dependency of the postmortem of the incident ticket `incident`, titled
/// `title`.
pub(super) fn ticket(incident: &str, title: &str) -> (TicketFields, Dependency) {
    let body = format!(
        "This is the postmortem of incident {incident} (\"{title}\"). The hub filed it when the \
         incident ticket was created, and it waits until that ticket closes.\n\n\
         1. Account for each hour of the incident from {incident}'s record: its comments, the \
         timeline the commander kept, the emergencies declared and ended, the tickets it \
         allowed and the daemon logs it cites. Write that timeline on this ticket, with what \
         broke, when each escalation fired, who worked it and what each did.\n\
         2. Name the root causes: why the fault happened, and why the normal handlers (tip \
         rounds, regression and justiciar tickets, upkeep's freeze) did not end it before an \
         incident was needed.\n\
         3. Land a guard for each root cause in Ignite, the checks or the fleet settings, with a \
         test that would have caught it. File a ticket only for a cause too large to fix here, \
         and link it.\n\n\
         Close this ticket with the root causes and the guard now in place for each, or one \
         sentence per cause saying why nothing can guard it. Read `ignite guide incident` and \
         `ignite guide justiciar` before anything else."
    );
    let metadata = BTreeMap::from([(POSTMORTEM_OF_KEY.to_owned(), Value::from(incident))]);
    let fields = TicketFields {
        title: Some(format!("Postmortem: {title}")),
        body: Some(body),
        ticket_type: Some(TicketType::Task),
        status: Some(Status::Open),
        priority: Some(1),
        labels: Some(vec![INCIDENT_LABEL.to_owned(), "tier:high".to_owned()]),
        metadata: Some(metadata),
        ..TicketFields::default()
    };
    let wait = Dependency {
        on: incident.to_owned(),
        kind: Some(EdgeKind::Blocks),
    };
    (fields, wait)
}
