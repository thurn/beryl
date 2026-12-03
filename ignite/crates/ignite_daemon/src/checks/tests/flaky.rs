//! What a flaky report says about the try in which its check failed: whether a signal ended
//! that try, and how many checks failed in its command.

use super::*;

/// A cargo-nextest run that a SIGTERM cancelled: nextest reports the test it killed as failed
/// in its JSON, and only its status line names the signal.
const CANCELLED: &str = "\
{\"type\":\"test\",\"event\":\"failed\",\"name\":\"core::core$a\",\"stdout\":\"test a ... \\n\"}
  Cancelling due to signal: 1 test still running
     SIGTERM [   0.036s] (   1/1) core a
warning: 0/1 tests were not run due to signal
";

#[test]
fn a_test_a_signal_killed_and_that_then_passed_is_reported_interrupted() {
    let world = world(MANIFEST, &[], FakeHistory::default());
    *world.launcher.listing.lock().unwrap() = NEXTEST_LISTING.to_owned();
    *world.launcher.nextest_run.lock().unwrap() =
        "{\"type\":\"test\",\"event\":\"ok\",\"name\":\"core::core$a\"}\n".to_owned();
    world
        .launcher
        .nextest_failures
        .lock()
        .unwrap()
        .push_back(CANCELLED.to_owned());
    let run = run(&world, &["rs:core::a"]);
    assert_eq!(outcome(&run, "rs:core::a"), Outcome::Flaky);
    let flaky = world.hub.flaky_reports();
    assert_eq!(flaky.len(), 1);
    assert!(flaky[0].interrupted, "{:?}", flaky[0]);
    assert_eq!(flaky[0].failed_in_command, 1);
}

#[test]
fn a_flaky_report_counts_every_check_that_failed_in_its_command() {
    let world = jsonl_world();
    world
        .launcher
        .script("unit:a", &[Some("fail"), Some("pass")]);
    world
        .launcher
        .script("unit:b", &[Some("fail"), Some("fail")]);
    run(&world, &["unit:a", "unit:b"]);
    let flaky = world.hub.flaky_reports();
    assert_eq!(flaky.len(), 1);
    assert_eq!(flaky[0].check.as_str(), "unit:a");
    assert_eq!(flaky[0].failed_in_command, 2);
    assert!(
        !flaky[0].interrupted,
        "a reported failure is the check's own"
    );
}
