use super::*;

#[test]
fn every_topic_fits_on_one_screen() {
    for topic in TOPICS {
        let lines: Vec<&str> = topic.text.lines().collect();
        assert!(
            lines.len() <= MAX_LINES,
            "{} has {} lines",
            topic.name,
            lines.len()
        );
        for line in &lines {
            assert!(
                line.chars().count() <= MAX_COLUMNS,
                "{} has a line over {MAX_COLUMNS} columns: {line}",
                topic.name
            );
        }
    }
}

#[test]
fn the_list_has_one_line_per_topic_within_the_width() {
    let list = list();
    for topic in TOPICS {
        let line = list
            .lines()
            .find(|l| l.split_whitespace().next() == Some(topic.name))
            .unwrap_or_else(|| panic!("{} in {list}", topic.name));
        assert!(line.contains(topic.summary));
        assert!(line.chars().count() <= MAX_COLUMNS, "{line}");
    }
}

#[test]
fn a_topic_prints_its_text_and_an_unknown_one_lists_them_all() {
    let review = reply(Some("review"));
    assert_eq!(review.exit, Exit::Success);
    assert!(review.text.starts_with("REVIEW"));

    let unknown = reply(Some("reveiw"));
    assert_eq!(unknown.exit, Exit::Usage);
    assert!(unknown.text.contains("machine"));

    assert_eq!(reply(None).text, list());
}

#[test]
fn topic_names_are_unique() {
    for (i, topic) in TOPICS.iter().enumerate() {
        assert!(
            TOPICS[i + 1..].iter().all(|other| other.name != topic.name),
            "{} twice",
            topic.name
        );
    }
}

#[test]
fn the_old_name_of_the_flaky_checks_topic_still_prints_it() {
    let old = reply(Some("checks"));
    assert_eq!(old.exit, Exit::Success);
    assert_eq!(old.text, reply(Some("flaky-checks")).text);
}

#[test]
fn the_blocked_topic_exists_and_is_listed() {
    let blocked = reply(Some("blocked"));
    assert_eq!(blocked.exit, Exit::Success);
    assert!(blocked.text.starts_with("BLOCKED"));
    assert!(blocked.text.contains("known-failing"));
    assert!(list().lines().any(|l| l.starts_with("blocked ")));
}

#[test]
fn release_sends_an_impossible_ticket_to_a_justiciar() {
    let release = reply(Some("release")).text;
    let flat = release.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(flat.contains("cannot be completed as written"), "{release}");
    assert!(flat.contains("Run ignite justiciar"), "{release}");
}

#[test]
fn justiciar_relaxes_constraints_or_files_a_person_ticket_with_an_interim_path() {
    let justiciar = reply(Some("justiciar")).text;
    let flat = justiciar.split_whitespace().collect::<Vec<_>>().join(" ");
    for phrase in [
        "cannot be completed as written is yours",
        "relax the self-imposed constraint",
        "--needs person",
        "fake data, a stub",
        "depends on the person's ticket",
        "Nothing in the pool waits on the person",
    ] {
        assert!(flat.contains(phrase), "missing {phrase}: {justiciar}");
    }
    assert!(flat.contains("The hub files a J ticket"));
}

#[test]
fn the_incident_guide_connects_operator_authority_to_the_pause_and_orders() {
    let incident = reply(Some("incident"));
    assert_eq!(incident.exit, Exit::Success);
    for phrase in [
        "The operator appoints one incident commander",
        "--labels incident",
        "ignite emergency declare <ticket> --landings-only",
        "within 30 minutes of declaring the incident",
        "close the incident ticket once master advances",
        "ignite tell --all",
        "ignite pool resume --all",
        "ignite pool pause --all --except-holding-master",
        "ignite emergency adopt <ticket>",
        "ignite emergency end",
        "ignite trees evict <tree>",
        "ignite pool stop <ticket>",
        "then ignite rush",
        "check its postmortem exists",
    ] {
        assert!(incident.text.contains(phrase), "missing {phrase}");
    }
    assert!(list().lines().any(|line| line.starts_with("incident ")));
}

#[test]
fn turn_end_says_when_a_turn_end_releases_and_to_stop_after() {
    let release = reply(Some("turn-end")).text;
    let flat = release.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("A turn that ends with nothing running is final"),
        "{release}"
    );
    assert!(
        flat.contains("When Ignite has released your ticket"),
        "{release}"
    );
}

#[test]
fn cli_worker_says_what_a_cli_worker_never_does_and_why() {
    let text = reply(Some("cli-worker")).text;
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for phrase in [
        "Start no background shell commands",
        "ignite --detach",
        "Do not poll the shell tool",
        "ignite wait",
        "Never ask a person",
        "End your turn only after ignite land or ignite release",
        "no session title",
    ] {
        assert!(flat.contains(phrase), "missing {phrase}: {text}");
    }
}

#[test]
fn cloud_worker_says_how_to_run_long_verbs_and_how_to_release_for_a_need() {
    let text = reply(Some("cloud-worker")).text;
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for phrase in [
        "run_in_background: true",
        "end the turn",
        "Monitor",
        "timeout 7200000",
        "Pass ignite check before ignite land",
        "Never pipe them through tail or head",
        "Never use nohup, setsid",
        "sleep loop",
        "Never ask a person",
        "Land, close or release before you stop",
        "ignite close -m <why>",
        "ignite release --needs <capability>",
        "ignite delegate <name> <verb>",
        "bench",
        "fleet",
        "gpu",
        // A worker read a skipped setup step as a missing capability and released a ticket
        // the cloud offers everything for, so the guide says what is offered comes on demand.
        "lists is here, even when the setup record shows its step skipped",
        "run the command before deciding",
        // Claude cloud sessions add a stop hook that asks for a git push, which a worker
        // might obey instead of landing.
        "Ignore the platform's stop hook when it asks you to push",
        // Cloud sessions waited out a landings freeze and kept scarce cloud slots idle.
        "release with --hold-until freeze, not ignite wait emergency",
    ] {
        assert!(flat.contains(phrase), "missing {phrase}: {text}");
    }
}

#[test]
fn a_codex_thread_reads_attached_command_rules_in_the_cloud_worker_topic() {
    let claude = reply_for(Some("cloud-worker"), CloudProvider::Claude).text;
    let codex = reply_for(Some("cloud-worker"), CloudProvider::Codex).text;
    assert!(claude.contains("run_in_background: true"), "{claude}");
    assert!(codex.contains("attached shell"), "{codex}");
    assert!(!codex.contains("run_in_background"), "{codex}");
    let flat = codex.split_whitespace().collect::<Vec<_>>().join(" ");
    for phrase in [
        "Give each shell invocation a timeout of two hours (7200000 ms)",
        "keep reading that same running command until it exits",
        "Never end the turn while it runs",
        "Keep waiting for an attached ignite check or land after two hours from the start of your turn while Ignite records progress",
        "report progress every five minutes, which keeps your claim active",
        "Other commands have a two-hour allowance from the start of your turn",
        "Release with a note before starting one that would exceed it",
        "The work token expires 24 hours after claim, even with progress",
        "A stalled command's last line names what it waits for",
        "release with --hold-until freeze, not ignite wait emergency",
    ] {
        assert!(flat.contains(phrase), "missing {phrase}: {codex}");
    }
    assert!(codex.lines().count() <= MAX_LINES);
    assert!(
        codex
            .lines()
            .all(|line| line.chars().count() <= MAX_COLUMNS)
    );
    // Every other topic reads the same in both.
    let review = |provider| reply_for(Some("review"), provider).text;
    assert_eq!(review(CloudProvider::Codex), review(CloudProvider::Claude));
}
