use super::*;

#[test]
fn a_command_in_a_code_span_or_at_a_line_start_is_named() {
    let named = |text: &str| named_in(text).map(HubCommand::text);
    assert_eq!(
        named("Read `ignite ledger --hours 24` and the fleet view."),
        Some("ignite ledger".to_owned())
    );
    assert_eq!(
        named("Then run:\n\n    ignite ticket close TX1 -m done\n"),
        Some("ignite ticket close".to_owned())
    );
    assert_eq!(
        named("Link them with `ignite ticket dep TX1 TX2`."),
        Some("ignite ticket dep".to_owned())
    );
    assert_eq!(
        named("Set `ignite ticket update TX1 --notes x` on each child."),
        Some("ignite ticket update".to_owned())
    );
}

#[test]
fn prose_and_cloud_commands_name_none() {
    for text in [
        "The ledger and the fleet view show where the time went.",
        "Comment with `ignite ticket comment TX1 x`, then `ignite close -m done`.",
        "Run `ignite check` and `ignite land`; read `ignite ticket show TX1`.",
        "`ignite release --needs fleet` when stuck.",
        "Not `ignite` alone, nor `ledger`.",
    ] {
        assert_eq!(named_in(text), None, "{text}");
    }
}

#[test]
fn only_whole_refusals_are_refused_by_the_executable() {
    let refused = |args: &[&str]| refused_whole(args).map(HubCommand::text);
    assert_eq!(
        refused(&["--json", "ledger", "--hours", "5"]),
        Some("ignite ledger".to_owned())
    );
    assert_eq!(
        refused(&["ticket", "close", "TX1"]),
        Some("ignite ticket close".to_owned())
    );
    assert_eq!(
        refused(&["fleet", "cloud", "on"]),
        Some("ignite fleet".to_owned())
    );
    // The session may update its own ticket's notes and file tickets in a batch.
    assert_eq!(
        refused(&["ticket", "update", "TX1", "--estimate", "30"]),
        None
    );
    assert_eq!(refused(&["ticket", "batch"]), None);
    assert_eq!(refused(&["ticket", "show", "TX1"]), None);
    assert_eq!(refused(&["close", "-m", "done"]), None);
}
