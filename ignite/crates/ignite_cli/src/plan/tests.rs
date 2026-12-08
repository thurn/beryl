//! The plan check against seeded graphs, with no hub.

use std::collections::{BTreeSet, HashSet};

use ignite_core::protocol::client::Exit;
use ignite_core::protocol::tickets::{Edge, EdgeKind, Status, Ticket, TicketType};
use serde_json::json;

use super::{Graphs, known};

const EPIC: &str = "ig9a";

fn ticket(id: &str, parent: &str, body: &str, labels: &[&str]) -> Ticket {
    serde_json::from_value(json!({
        "id": id, "parent": (!parent.is_empty()).then_some(parent), "next_child": 1, "title": id, "body": body,
        "type": "task", "status": "open", "priority": 2, "assignee": null,
        "labels": labels, "defer_until": null, "close_reason": null,
        "created_at": "2026-11-18T00:00:00.000Z", "created_by": "t",
        "updated_at": "2026-11-18T00:00:00.000Z", "closed_at": null, "version": 1,
    }))
    .unwrap()
}

fn edge(src: &str, dst: &str) -> Edge {
    serde_json::from_value(json!({"src": src, "dst": dst})).unwrap()
}

fn id(n: u32) -> String {
    format!("{EPIC}.{n}")
}

fn report(tickets: &[Ticket], edges: &[Edge], ready: &[String]) -> Vec<String> {
    full_report(tickets, edges, ready)
        .into_iter()
        .filter(|line| !line.starts_with("agent effort") && !line.starts_with("needs estimate"))
        .collect()
}

fn full_report(tickets: &[Ticket], edges: &[Edge], ready: &[String]) -> Vec<String> {
    let ready: HashSet<String> = ready.iter().cloned().collect();
    let machines: BTreeSet<String> = ["jarvis"].map(str::to_owned).into();
    Graphs {
        epic: EPIC,
        tickets,
        everything: tickets,
        edges,
        ready: &ready,
        machines: &machines,
        providers: &["claude".to_owned()].into(),
        repository: None,
    }
    .reply()
    .text
    .lines()
    .map(str::to_owned)
    .collect()
}

#[test]
fn the_forecast_includes_closed_reviews_reserves_and_flags_missing_leaf_estimates() {
    let mut review = ticket(&id(1), EPIC, "Review the next phase", &[]);
    review.status = Status::Closed;
    review.estimate_minutes = Some(15);
    review.unfiled_minutes = Some(240);
    let mut build = ticket(&id(2), EPIC, "Implement the first phase", &[]);
    build.estimate_minutes = Some(90);
    let mut phase = ticket(&id(3), EPIC, "Phase two", &[]);
    phase.ticket_type = TicketType::Milestone;
    let verify = ticket(&id(4), EPIC, "Verify the outcome", &[]);
    let lines = full_report(&[review, build, phase, verify], &[], &[]);
    assert_eq!(
        lines[2..4],
        [
            "agent effort   5h 30m estimated left · 4h unfiled · 1 unestimated ticket",
            "needs estimate .4",
        ]
    );
}

#[test]
fn a_seeded_epic_reproduces_the_documents_example_line_for_line() {
    let tickets: Vec<Ticket> = (1..=41)
        .map(|n| {
            let body = match n {
                19 | 27 => "Nothing to read.".to_owned(),
                7 => "Edits `crates/seven.rs`.".to_owned(),
                12 => "Edits `crates/twelve.rs`.".to_owned(),
                _ => "Edits `crates/shared.rs`.".to_owned(),
            };
            let labels: &[&str] = if n == 31 || n == 33 {
                &["lane:replay"]
            } else {
                &[]
            };
            ticket(&id(n), EPIC, &body, labels)
        })
        .collect();
    let mut edges: Vec<Edge> = [(4, 1), (9, 4), (15, 9), (22, 15), (30, 22)]
        .iter()
        .map(|&(a, b)| edge(&id(a), &id(b)))
        .collect();
    edges.push(edge(&id(12), &id(7)));
    let ready: Vec<String> = (1..=41)
        .filter(|n| ![4, 9, 15, 22, 30, 12].contains(n))
        .take(17)
        .map(id)
        .collect();
    assert_eq!(
        report(&tickets, &edges, &ready),
        [
            "tickets        41, ready at the start 17",
            "longest chain  6: ig9a.1 > .4 > .9 > .15 > .22 > .30",
            "suspect edge   .12 depends on .7, and they name no file in common",
            "no files       .19, .27 name no files to read",
            "lane           lane:replay holds .31 and .33, which do not depend on each other",
        ]
        .map(|line| line.replace("ig9a.1 >", "Tig9a.1 >"))
    );
}

#[test]
fn a_clean_epic_reports_only_its_shape() {
    let tickets = [
        ticket(&id(1), EPIC, "`a/x.rs`", &["lane:one"]),
        ticket(&id(2), EPIC, "`a/x.rs`", &["lane:one"]),
    ];
    let edges = [edge(&id(2), &id(1))];
    assert_eq!(
        report(&tickets, &edges, &[id(1)]),
        [
            "tickets        2, ready at the start 1",
            "longest chain  2: Tig9a.1 > .2"
        ]
    );
}

#[test]
fn unknown_machine_and_provider_pins_are_reported() {
    let tickets = [
        ticket(
            &id(1),
            EPIC,
            "`a.rs`",
            &["machine:cygnus", "provider:codex"],
        ),
        ticket(
            &id(2),
            EPIC,
            "`a.rs`",
            &["machine:jarvis", "provider:claude"],
        ),
        ticket(&id(3), EPIC, "`a.rs`", &["needs:person"]),
        ticket("ig9a.1.1", &id(1), "`a.rs`", &["provider:CLAUDE"]),
    ];
    let lines = report(&tickets, &[], &[]);
    assert_eq!(
        lines[2..],
        [
            "no machine     .1 is pinned to cygnus, which the fleet does not know",
            "no provider    .1 is pinned to codex, which the fleet does not know",
            "no machine     .1.1 is pinned to cygnus, which the fleet does not know",
        ]
    );
}

#[test]
fn a_dependency_on_an_epic_a_report_with_dependents_and_a_moved_ticket_each_get_a_line() {
    let mut sub = ticket(&id(1), EPIC, "`a.rs`", &[]);
    sub.next_child = 2;
    let child = ticket("ig9a.1.1", &id(1), "`a.rs`", &[]);
    let measure = ticket(&id(2), EPIC, "`a.rs`", &["report"]);
    let user = ticket(&id(3), EPIC, "`a.rs`", &[]);
    let waiter = ticket(&id(4), EPIC, "`a.rs`", &[]);
    // Created under another epic, then moved here.
    let moved = ticket("other.5", EPIC, "`a.rs`", &[]);
    let other = ticket("other", "", "", &[]);
    let tickets = [sub, child, measure, user, waiter, moved];
    let mut everything = tickets.to_vec();
    everything.push(other);
    let edges = [
        edge(&id(4), &id(1)),
        edge(&id(3), &id(2)),
        edge("ig9a.1.1", &id(2)),
    ];
    let ready = HashSet::new();
    let machines = BTreeSet::new();
    let lines = Graphs {
        epic: EPIC,
        tickets: &tickets,
        everything: &everything,
        edges: &edges,
        ready: &ready,
        machines: &machines,
        providers: &["claude".to_owned()].into(),
        repository: None,
    }
    .reply()
    .text;
    let lines: Vec<_> = lines.lines().collect();
    assert_eq!(
        lines[4..],
        [
            "epic edge      .4 depends on the epic .1; depend on the ticket that needs its result",
            "report         .2 is labeled report, and .3 and .1.1 depend on it",
            "moved in       Tother.5 was moved in from the open epic Tother",
        ]
    );
}

#[test]
fn a_files_line_names_files_short_paths_resolve_and_missing_paths_are_reported() {
    let repository = super::Repository {
        root: ignite_core::test_files::temp_dir().join("ignite-plan-no-such-checkout"),
        tracked: ["rust/client/crates/game_scene/src/style.rs", "tools/b.py"]
            .map(str::to_owned)
            .to_vec(),
    };
    // .1 names its files without backquotes, one by a short path; .2 names the full path and
    // depends on .1, so the two share a file once the short path resolves.
    let tickets = [
        ticket(
            &id(1),
            EPIC,
            "Files: game_scene/src/style.rs, tools/b.py",
            &[],
        ),
        ticket(
            &id(2),
            EPIC,
            "Edit `rust/client/crates/game_scene/src/style.rs` and `tools/gone.py`, \
             not `ticket.body`, and write `$CACHE/x.json`, `data/<target>.json` and `game_scene/src/...`.",
            &[],
        ),
    ];
    let edges = [edge(&id(2), &id(1))];
    let ready: HashSet<String> = [id(1)].into_iter().collect();
    let machines = BTreeSet::new();
    let lines = Graphs {
        epic: EPIC,
        tickets: &tickets,
        everything: &tickets,
        edges: &edges,
        ready: &ready,
        machines: &machines,
        providers: &["claude".to_owned()].into(),
        repository: Some(&repository),
    }
    .reply()
    .text;
    let lines: Vec<_> = lines.lines().collect();
    assert_eq!(
        lines[4..],
        ["missing file   .2 names tools/gone.py, which does not exist"]
    );
}

#[test]
fn plan_check_points_to_the_crate_for_a_missing_edit_path() {
    let repository = super::Repository {
        root: ignite_core::test_files::temp_dir().join("ignite-plan-no-such-checkout"),
        tracked: [
            "client/crates/game_hud/src/prompts/number/view.rs",
            "client/crates/shared/src/lib.rs",
            "engine/crates/shared/src/lib.rs",
        ]
        .map(str::to_owned)
        .to_vec(),
    };
    let tickets = [
        ticket(&id(1), EPIC, "Edit crates: game_hud, shared, missing", &[]),
        ticket(
            &id(2),
            EPIC,
            "Edit crates: game_hud, shared\n\
             Files: game_hud/src/prompts/number/view.rs, engine/crates/shared/src/lib.rs",
            &[],
        ),
        ticket(&id(3), EPIC, "Review the `game_hud` replay.", &[]),
    ];
    let report = Graphs {
        epic: EPIC,
        tickets: &tickets,
        everything: &tickets,
        edges: &[],
        ready: &HashSet::new(),
        machines: &BTreeSet::new(),
        providers: &BTreeSet::new(),
        repository: Some(&repository),
    }
    .reply();
    assert_eq!(report.exit, Exit::Success);
    assert_eq!(
        report
            .text
            .lines()
            .filter(|line| line.starts_with("crate path"))
            .collect::<Vec<_>>(),
        [
            "crate path     .1 declares game_hud. Name a file to edit under client/crates/game_hud/.",
            "crate path     .1 declares missing. Name a file to edit with a repository-relative path in that crate.",
            "crate path     .1 declares shared. Name a file to edit under client/crates/shared/ or engine/crates/shared/.",
        ]
    );
}

#[test]
fn a_plan_with_an_external_blocker_fails_and_names_the_edge() {
    let mut epic = ticket(EPIC, "", "", &[]);
    epic.ticket_type = TicketType::Epic;
    let mut nested = ticket(&id(1), EPIC, "", &[]);
    nested.ticket_type = TicketType::Epic;
    let work = ticket("ig9a.1.1", &id(1), "`a.rs`", &[]);
    let sibling = ticket(&id(2), EPIC, "`a.rs`", &[]);
    let mut finished = ticket(&id(3), EPIC, "`a.rs`", &[]);
    finished.status = Status::Closed;
    let outside = ticket("TOTHER", "", "", &[]);
    let unrelated = ticket("TNEAR", "", "", &[]);
    let tickets = [nested, work, sibling, finished];
    let mut everything = tickets.to_vec();
    everything.extend([epic, outside, unrelated]);
    let mut edges = vec![
        edge("ig9a.1.1", &id(2)),
        Edge {
            kind: EdgeKind::Related,
            ..edge("ig9a.1.1", "TNEAR")
        },
        edge(&id(3), "TOTHER"),
        edge("TNEAR", &id(2)),
    ];
    let reply = |edges: &[Edge]| {
        Graphs {
            epic: EPIC,
            tickets: &tickets,
            everything: &everything,
            edges,
            ready: &HashSet::new(),
            machines: &BTreeSet::new(),
            providers: &BTreeSet::new(),
            repository: None,
        }
        .reply()
    };
    // An external edge the user approved is the user's choice, so the plan still passes.
    edges.push(Edge {
        external: true,
        ..edge(&id(2), "TOTHER")
    });
    assert_eq!(reply(&edges).exit, Exit::Success);
    edges.push(edge("ig9a.1.1", "TOTHER"));
    let failed = reply(&edges);
    assert_eq!(failed.exit, Exit::CheckFailed);
    assert_eq!(
        failed
            .text
            .lines()
            .filter(|line| line.starts_with("external edge"))
            .collect::<Vec<_>>(),
        ["external edge  Tig9a.1.1 depends on TOTHER outside epic Tig9a"]
    );
}

#[test]
fn the_live_graph_gains_the_epic_and_its_closed_tickets_once_each() {
    let mut epic = ticket(EPIC, "", "", &[]);
    epic.ticket_type = TicketType::Epic;
    epic.status = Status::Closed;
    let open = ticket(&id(1), EPIC, "", &[]);
    let mut closed = ticket(&id(2), EPIC, "", &[]);
    closed.status = Status::Closed;
    let elsewhere = ticket("TOTHER", "", "", &[]);
    let everything = known(vec![open.clone(), elsewhere], epic, &[open, closed]);
    let ids: Vec<&str> = everything.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, [id(1).as_str(), "TOTHER", EPIC, id(2).as_str()]);
}
