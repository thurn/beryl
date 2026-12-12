use super::*;

use ignite_core::protocol::delegation::decode;

fn at(seconds: f64) -> Timestamp {
    Timestamp::parse("2026-12-01T00:00:00Z")
        .unwrap()
        .plus_seconds(seconds)
}

fn session(name: &str) -> CloudSessionId {
    CloudSessionId::new(name).unwrap()
}

fn ticket() -> TicketId {
    TicketId::new("T1.2").unwrap()
}

fn request(name: &str) -> DelegationRequest {
    DelegationRequest {
        name: name.to_owned(),
        args: vec!["find".to_owned(), "abc".to_owned()],
    }
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

fn result_of(read: Read) -> DelegationResult {
    match read {
        Read::Done(body) => decode(&body).unwrap().0,
        other => panic!("expected a result, got {other:?}"),
    }
}

#[test]
fn a_machine_that_runs_the_delegate_takes_it_and_its_session_reads_the_result_once() {
    let hub = Delegations::default();
    let (a, b) = (
        session("cse_aaaaaaaaaaaaaaaaaaaa"),
        session("cse_bbbbbbbbbbbbbbbbbbbb"),
    );
    let id = hub
        .submit(&ticket(), &a, &request("video"), &[], at(0.0))
        .unwrap();
    assert_eq!(hub.take(&names(&["other"]), "mac", at(1.0)), None);
    let job = hub.take(&names(&["video"]), "mac", at(1.0)).unwrap();
    assert_eq!((job.id.as_str(), job.args.len()), (id.as_str(), 2));
    assert_eq!(hub.take(&names(&["video"]), "mac2", at(1.0)), None);
    assert!(matches!(
        hub.read(&id, &a, Duration::ZERO, at(2.0)),
        Read::Pending(DelegationPending {
            state: DelegationState::Running,
            ..
        })
    ));
    assert_eq!(
        hub.finish(&id, "mac2", b"x".to_vec(), at(3.0)),
        Err(NotTaken::Unknown),
        "only the machine running it may send its result"
    );
    let done = DelegationResult {
        exit: Some(0),
        stdout: "hello".to_owned(),
        ..DelegationResult::default()
    };
    hub.finish(&id, "mac", encode(&done, &[]), at(3.0)).unwrap();
    assert_eq!(
        hub.read(&id, &b, Duration::ZERO, at(4.0)),
        Read::Unknown,
        "another session cannot read it"
    );
    assert_eq!(result_of(hub.read(&id, &a, Duration::ZERO, at(4.0))), done);
    assert_eq!(hub.read(&id, &a, Duration::ZERO, at(4.0)), Read::Unknown);
}

#[test]
fn a_read_waiting_for_a_result_returns_when_it_arrives() {
    let hub = Arc::new(Delegations::default());
    let a = session("cse_aaaaaaaaaaaaaaaaaaaa");
    let id = hub
        .submit(&ticket(), &a, &request("video"), &[], at(0.0))
        .unwrap();
    hub.take(&names(&["video"]), "mac", at(1.0)).unwrap();
    let sender = {
        let (hub, id) = (hub.clone(), id.clone());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            hub.finish(
                &id,
                "mac",
                encode(&DelegationResult::default(), &[]),
                at(2.0),
            )
            .unwrap();
        })
    };
    let read = hub.read(&id, &a, Duration::from_secs(10), at(2.0));
    sender.join().unwrap();
    assert!(matches!(read, Read::Done(_)), "{read:?}");
}

#[test]
fn a_command_nobody_takes_or_finishes_fails_with_the_reason() {
    let hub = Delegations::default();
    let a = session("cse_aaaaaaaaaaaaaaaaaaaa");
    // A machine that serves `video` asked once, then took nothing.
    hub.note_ask(&names(&["video"]), "mac", at(0.0));
    let queued = hub
        .submit(&ticket(), &a, &request("video"), &[], at(0.0))
        .unwrap();
    let error = result_of(hub.read(&queued, &a, Duration::ZERO, at(QUEUED_FOR_S)))
        .error
        .unwrap();
    assert!(
        error.contains("no fleet machine that runs `video`"),
        "{error}"
    );

    let running = hub
        .submit(&ticket(), &a, &request("video"), &[], at(100.0))
        .unwrap();
    hub.take(&names(&["video"]), "mac", at(100.0)).unwrap();
    let late = at(100.0 + RUNNING_FOR_S);
    let error = result_of(hub.read(&running, &a, Duration::ZERO, late))
        .error
        .unwrap();
    assert!(error.starts_with("mac took the command"), "{error}");
}

#[test]
fn requests_past_a_sessions_limit_or_malformed_are_refused() {
    let hub = Delegations::default();
    let a = session("cse_aaaaaaaaaaaaaaaaaaaa");
    for _ in 0..MAX_PENDING_PER_SESSION {
        hub.submit(&ticket(), &a, &request("video"), &[], at(0.0))
            .unwrap();
    }
    assert!(matches!(
        hub.submit(&ticket(), &a, &request("video"), &[], at(0.0)),
        Err(Refused::Busy(_))
    ));
    let b = session("cse_bbbbbbbbbbbbbbbbbbbb");
    hub.submit(&ticket(), &b, &request("video"), &[], at(0.0))
        .unwrap();
    assert!(matches!(
        hub.submit(&ticket(), &b, &request("Video!"), &[], at(0.0)),
        Err(Refused::Invalid(_))
    ));
    let mut long = request("video");
    long.args.push("x".repeat(MAX_DELEGATE_ARG_BYTES + 1));
    assert!(matches!(
        hub.submit(&ticket(), &b, &long, &[], at(0.0)),
        Err(Refused::Invalid(_))
    ));
}

#[test]
fn listeners_of_one_database_share_the_commands() {
    let path = Path::new("/nonexistent/delegations-test/hub.db");
    assert!(Arc::ptr_eq(
        &Delegations::for_database(path),
        &Delegations::for_database(path)
    ));
    assert!(!Arc::ptr_eq(
        &Delegations::for_database(path),
        &Delegations::for_database(Path::new("/nonexistent/other/hub.db"))
    ));
}

fn daemon(name: &str, version: &str) -> Daemon {
    Daemon {
        name: name.to_owned(),
        version: version.to_owned(),
    }
}

#[test]
fn a_delegate_no_running_daemon_serves_is_refused_at_once_naming_their_versions() {
    let hub = Delegations::default();
    let a = session("cse_aaaaaaaaaaaaaaaaaaaa");
    let daemons = [daemon("mac", "0be0f08cd"), daemon("mac2", "0be0f08cd")];
    // Two fake daemons: `mac` asks for `video` only, and `mac2` serves nothing.
    hub.note_ask(&names(&["video"]), "mac", at(0.0));
    let later = at(LISTEN_FOR_S + 1.0);

    let refused = hub.submit(&ticket(), &a, &request("efficiency"), &daemons, later);
    let Err(Refused::Unserved(message)) = refused else {
        panic!("expected a refusal, got {refused:?}");
    };
    assert!(message.contains("`efficiency` delegate yet"), "{message}");
    assert!(
        message.contains("0be0f08cd (mac), 0be0f08cd (mac2)"),
        "{message}"
    );
    assert!(
        message.contains("without adding `needs:fleet`"),
        "{message}"
    );

    let id = hub
        .submit(&ticket(), &a, &request("video"), &daemons, later)
        .unwrap();
    assert!(hub.take(&names(&["video"]), "mac", later).is_some());
    assert!(matches!(
        hub.read(&id, &a, Duration::ZERO, later),
        Read::Pending(_)
    ));
}

#[test]
fn a_hub_that_just_started_does_not_count_a_delegate_as_unserved() {
    let hub = Delegations::default();
    let a = session("cse_aaaaaaaaaaaaaaaaaaaa");
    // Nobody has asked yet, but the hub has only just started listening.
    hub.submit(&ticket(), &a, &request("video"), &[], at(0.0))
        .unwrap();
}
