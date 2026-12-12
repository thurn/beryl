use super::*;

fn own() -> TicketId {
    TicketId::new("EH9W5.1.17").unwrap()
}

#[test]
fn hub_reads_and_other_tickets_writes_are_refused() {
    assert_eq!(
        refused(&["ledger", "--hours", "168"], &own()).as_deref(),
        Some("ignite ledger")
    );
    assert_eq!(
        refused(&["--json", "fleet"], &own()).as_deref(),
        Some("ignite fleet")
    );
    assert_eq!(
        refused(&["ticket", "dep", "add", "A", "B"], &own()).as_deref(),
        Some("ignite ticket dep add")
    );
    assert_eq!(
        refused(&["ticket", "update", "MMGWN", "--notes-file", "n"], &own()).as_deref(),
        Some("ignite ticket update MMGWN")
    );
}

#[test]
fn the_session_may_work_its_own_ticket() {
    for args in [
        &["ticket", "update", "EH9W5.1.17", "--notes", "x"][..],
        &["ticket", "update", "eh9w5.1.17"],
        &["ticket", "show", "MMGWN"],
        &["ticket", "dep", "list", "MMGWN"],
        &["ticket", "create", "follow-up"],
        &["close", "-m", "done"],
        &["land"],
    ] {
        assert_eq!(refused(args, &own()), None, "{args:?}");
    }
}

#[test]
fn a_ticket_names_a_command_in_backquotes_or_prose() {
    let text = "Read its notes, then rewrite them with `ignite ticket update MMGWN --notes-file`.";
    assert_eq!(
        named_in(text, &own()).as_deref(),
        Some("ignite ticket update MMGWN")
    );
    let text = "Compare with ignite flaky evidence, then land.";
    assert_eq!(named_in(text, &own()).as_deref(), Some("ignite flaky"));
}

#[test]
fn a_placeholder_its_own_id_or_another_word_is_not_a_refused_command() {
    for text in [
        "Record the choice with `ignite ticket update <id> --notes`.",
        "Record the choice with ignite ticket update EH9W5.1.17.",
        "Run `ignite test rust:` and `ignite land`.",
        "Ignite fleet machines take it.",
        "the ignite_records table",
    ] {
        assert_eq!(named_in(text, &own()), None, "{text}");
    }
}
