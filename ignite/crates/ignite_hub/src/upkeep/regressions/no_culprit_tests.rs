//! A tip's culprit search that found the check already failing at its last good commit names
//! no landing, so the regression is filed without a link to any landing.

use ignite_core::ids::{CheckName, Commit};
use ignite_core::protocol::hub::{FoundBy, RegressionReport};
use ignite_core::tipround::CulpritSearch;
use ignite_core::traits::Clock;
use ignite_store::hub;

use super::file;
use crate::upkeep::filing::UPKEEP;
use crate::upkeep::tests::{start, ticket};

#[test]
fn a_failure_older_than_the_range_is_filed_without_a_culprit() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let why = "the check also fails at the last good commit 0000aaa, so the cause is older than \
               this range or lies outside the repository";
    let report = RegressionReport {
        check: CheckName::new("rust:a::b").unwrap(),
        first_bad: Commit::new("1111").unwrap(),
        last_good: Commit::new("0000aaa").unwrap(),
        caused_by: None,
        output: "assertion failed".to_owned(),
        suspects: Vec::new(),
        platform: None,
        search: Some(CulpritSearch::EndedEarly {
            runs: 2,
            candidates: 0,
            why: why.to_owned(),
        }),
        found_by: FoundBy::TipVerification,
        detected_at: None,
    };

    let (id, _) = file(&mut conn, UPKEEP, &report, clock.now()).unwrap();

    let body = ticket(&conn, &id).body;
    assert!(
        body.contains(&format!(
            "culprit: the search ended after 2 runs, because {why}; no landing between the \
             commits below is the culprit"
        )),
        "{body}"
    );
    assert!(!body.contains("caused-by"), "{body}");
    let edges: i64 = conn
        .query_row("SELECT COUNT(*) FROM edges WHERE src = ?1", [&id], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(edges, 0);
}
