//! The fleet report: only the hub's machine runs it, since only its efficiency dashboard
//! imports every machine's rows.

use std::fs;

use ignite_core::traits::RunResult;

use super::post_new_rows;
use super::tests::{Scratch, args, grow_transcripts, setup_with, write_export};

const FLEET: &str = "fleet = [\"dash\", \"fleet\", \"--json\"]\n";

#[test]
fn the_hub_machine_posts_its_fleet_report() {
    let scratch = Scratch::new("fleet-hub");
    let s = setup_with(&scratch, true, FLEET);
    grow_transcripts(&scratch, "a.jsonl");
    // The test configuration's hub is at `localhost`, so an export from the host `localhost`
    // is the hub machine's own.
    let out = s.state.with_extension("export.jsonl");
    fs::create_dir_all(out.parent().unwrap()).unwrap();
    fs::write(
        &out,
        "{\"export\": 1, \"host\": \"localhost\", \"schema\": 20}\n",
    )
    .unwrap();
    let report = scratch.0.join("fleet.out");
    fs::write(&report, "{\"metric\": null, \"metrics\": []}\n").unwrap();
    s.launcher.script(
        &["dash", "fleet"],
        RunResult {
            exit: Some(0),
            output: report,
            usage: ignite_core::protocol::Usage::default(),
            hung: false,
        },
    );
    post_new_rows(&s.ctx, &s.state).unwrap();
    let runs = s.launcher.runs();
    assert_eq!(args(&runs[2]), ["dash", "fleet", "--json"]);
    let imports = s.hub.metrics_imports();
    let fleet: Vec<_> = imports.iter().filter(|i| i.source == "fleet").collect();
    assert_eq!(fleet.len(), 1);
    assert_eq!(fleet[0].rows.len(), 1);
    assert!(fleet[0].rows[0].get("metrics").is_some());
}

#[test]
fn other_machines_do_not_run_the_fleet_report() {
    let scratch = Scratch::new("fleet-other");
    let s = setup_with(&scratch, true, FLEET);
    grow_transcripts(&scratch, "a.jsonl");
    write_export(&s, 1);
    post_new_rows(&s.ctx, &s.state).unwrap();
    assert!(
        s.launcher
            .runs()
            .iter()
            .all(|run| args(run)[..2] != ["dash", "fleet"])
    );
    assert!(s.hub.metrics_imports().iter().all(|i| i.source != "fleet"));
}
