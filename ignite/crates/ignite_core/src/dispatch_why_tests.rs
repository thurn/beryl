//! Tests of the reasons `why_nothing` gives, each on a snapshot `next_for` offers nothing for.

use super::*;
use crate::config::Os;
use crate::dispatch::{SavedWork, next_for};
use crate::ids::{MachineId, SessionId, TicketId};
use crate::protocol::hub::IdleWorker;
use crate::time::Timestamp;

fn machine() -> MachineFree {
    MachineFree {
        room: None,
        machine: MachineId::new("jarvis").unwrap(),
        os: Os::Macos,
        idle_workers: vec![IdleWorker {
            session: SessionId::new("local_a").unwrap(),
            app: "claude".to_owned(),
            models: vec!["opus".to_owned(), "sonnet".to_owned()],
            model_ids: std::collections::BTreeMap::new(),
            default_model: None,
        }],
        free_ticket_trees: 4,
        free_cores: 1.0,
        admit_cores: Some(15.0),
        pressure: None,
        families: Vec::new(),
        name: Some("jarvis".to_owned()),
        justiciar_only: false,
        master_only: false,
        explain: true,
        offers: None,
        cloud: false,
        refuse_paths: Vec::new(),
    }
}

fn ticket(name: &str, cores: f64) -> ReadyTicket {
    ReadyTicket {
        id: TicketId::new(name).unwrap(),
        kind: TicketKind::Ordinary,
        holds_tip: false,
        saved_work: SavedWork::None,
        epic: crate::shares::Group::General,
        allocation: 100,
        inherited_weight: None,
        chain: 0,
        created_at: Timestamp::from_millis(1_000),
        labels: Vec::new(),
        expected_cores: cores,
        needs_build_slot: false,
        families: Vec::new(),
        explicit_families: false,
        files: Vec::new(),
        saved_files: Vec::new(),
        saving: None,
        pins: crate::pins::Pins::default(),
        needs_os: None,
        needs: Vec::new(),
    }
}

/// The reason, after checking that dispatch really offers nothing for the snapshot.
fn why(free: &MachineFree, ready: &[ReadyTicket], order: &[Group]) -> String {
    assert_eq!(next_for(free, ready, order, None, &[]), None);
    why_nothing(free, ready, order)
}

const ALL: [Group; 1] = [Group::General];

#[test]
fn an_empty_queue_says_to_file_tickets() {
    assert_eq!(
        why(&machine(), &[], &ALL),
        "no ready ticket is offered: file tickets, or release an epic"
    );
}

#[test]
fn tickets_too_large_for_the_room_left_wait_for_cores() {
    let ready = [ticket("TA", 2.5), ticket("TB", 4.0)];
    assert_eq!(
        why(&machine(), &ready, &ALL),
        "2 ready tickets wait for cores: the smallest expects 2.5, and 1.0 of the machine's \
         admitted cores are free"
    );
}

#[test]
fn tickets_for_another_machine_are_not_for_these_workers() {
    let mut other = ticket("TA", 0.5);
    other.pins.machine = Some("multivac".to_owned());
    assert_eq!(
        why(&machine(), &[other], &ALL),
        "1 ready ticket, none for this machine: pinned to multivac"
    );
}

#[test]
fn a_ticket_whose_epic_is_at_its_cap_waits_for_the_cap() {
    let mut capped = ticket("TA.1", 0.5);
    capped.epic = Group::Epic(TicketId::new("TA").unwrap());
    assert_eq!(
        why(&machine(), &[capped], &ALL),
        "1 ready ticket for this machine, all in epics at their --max-workers cap"
    );
}

#[test]
fn the_last_idle_worker_kept_for_justiciar_tickets_says_so() {
    let mut free = machine();
    free.justiciar_only = true;
    assert_eq!(
        why(&free, &[ticket("TA", 0.5)], &ALL),
        "the last idle worker is kept for justiciar tickets, and none is ready"
    );
}

#[test]
fn no_free_tree_comes_before_the_tickets() {
    let mut free = machine();
    free.free_ticket_trees = 0;
    assert_eq!(
        why(&free, &[ticket("TA", 0.5)], &ALL),
        "no ticket tree is free"
    );
}

#[test]
fn blocker_names_the_first_limit_a_person_would_lift() {
    let free = machine();
    assert_eq!(
        blocker(&free, &ticket("TA", 4.0)).as_deref(),
        Some("needs 4.0 cores, 1.0 free")
    );
    assert_eq!(blocker(&free, &ticket("TA", 0.5)), None);

    let mut pinned = ticket("TA", 0.5);
    pinned.pins.machine = Some("cygnus".to_owned());
    pinned.pins.provider = Some("codex".to_owned());
    assert_eq!(
        blocker(&free, &pinned).as_deref(),
        Some("pinned to machine cygnus")
    );
    pinned.pins.machine = None;
    assert_eq!(
        blocker(&free, &pinned).as_deref(),
        Some("pinned to provider codex")
    );
    pinned.needs_os = Some(Os::Windows);
    assert_eq!(blocker(&free, &pinned).as_deref(), Some("needs windows"));

    let mut busy = machine();
    busy.idle_workers.clear();
    assert_eq!(
        blocker(&busy, &ticket("TA", 0.5)).as_deref(),
        Some("every worker is busy")
    );

    let mut treeless = machine();
    treeless.free_ticket_trees = 0;
    assert_eq!(
        blocker(&treeless, &ticket("TA", 0.5)).as_deref(),
        Some("no free ticket tree")
    );

    let mut fable = ticket("TA", 0.5);
    fable.labels = vec!["tier:fable".to_owned()];
    assert_eq!(
        blocker(&free, &fable).as_deref(),
        Some("no idle worker runs fable")
    );

    let mut paused = machine();
    paused.master_only = true;
    assert_eq!(
        blocker(&paused, &ticket("TA", 0.5)).as_deref(),
        Some(MASTER_ONLY)
    );
    let mut regression = ticket("TA", 40.0);
    regression.kind = TicketKind::Regression;
    assert_eq!(blocker(&paused, &regression), None);
}

#[test]
fn order_lists_each_ticket_once_in_the_order_next_for_tries_them() {
    use crate::dispatch::{Stage, order};
    let epic = Group::Epic(TicketId::new("TE").unwrap());
    let mut late = ticket("TB", 0.5);
    late.epic.clone_from(&epic);
    let mut regression = ticket("TC", 0.5);
    regression.kind = TicketKind::Regression;
    regression.labels = vec![JUSTICIAR.to_owned()];
    let capped = {
        let mut t = ticket("TD", 0.5);
        t.epic = Group::Epic(TicketId::new("TF").unwrap());
        t
    };
    let ready = [ticket("TA", 0.5), late, regression, capped];
    let listed: Vec<(String, Stage)> = order(&ready, &[epic, Group::General], None)
        .into_iter()
        .map(|(t, stage)| (t.id.to_string(), stage))
        .collect();
    assert_eq!(
        listed,
        vec![
            ("TC".to_owned(), Stage::Justiciar),
            ("TB".to_owned(), Stage::Group),
            ("TA".to_owned(), Stage::Group),
        ]
    );
}

#[test]
fn a_ticket_needing_a_capability_the_machine_lacks_names_the_need() {
    use crate::needs::{Capability, Need, NeedSource};
    let mut free = machine();
    free.offers = Some(vec!["gpu".to_owned()]);
    let mut needy = ticket("T1", 1.0);
    needy.needs = vec![Need {
        capability: Capability::new("arena"),
        source: NeedSource::Label,
    }];
    assert_eq!(blocker(&free, &needy).as_deref(), Some("needs arena"));
    assert!(
        why(&free, std::slice::from_ref(&needy), &[Group::General]).contains("such as arena"),
        "{}",
        why(&free, std::slice::from_ref(&needy), &[Group::General])
    );
    // A machine whose offers are unknown offers every capability.
    free.offers = None;
    assert_eq!(blocker(&free, &needy), None);
    free.offers = Some(vec!["arena".to_owned()]);
    assert_eq!(blocker(&free, &needy), None);
}
