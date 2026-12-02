use serde::Serialize;
use serde::de::DeserializeOwned;

use super::*;
use crate::protocol::cli::TranscriptKind;

fn round_trip<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(value: &T) {
    let json = serde_json::to_string(value).unwrap();
    assert_eq!(&serde_json::from_str::<T>(&json).unwrap(), value, "{json}");
}

fn session() -> CloudSessionId {
    "cse_01AbCdEfGhIjKlMnOpQrStUv".parse().unwrap()
}

fn ticket() -> TicketId {
    "EQ1Q2.1".parse().unwrap()
}

fn at(seconds: f64) -> Timestamp {
    Timestamp::EPOCH.plus_seconds(seconds)
}

#[test]
fn every_message_round_trips() {
    round_trip(&CloudLaunch {
        ticket: ticket(),
        tier: "light".to_owned(),
        code: "c0de".to_owned(),
        code_expires_at: at(900.0),
        listener: "https://hub.example:8444".to_owned(),
    });
    round_trip(&ExchangeRequest {
        code: "c0de".to_owned(),
    });
    round_trip(&ExchangeReply {
        session: session(),
        ticket: ticket(),
        machine: format!("cloud-{}", session()),
        work_token: "w".repeat(64),
        work_expires_at: at(86_400.0),
        report_token: "r".repeat(64),
        report_expires_at: at(93_600.0),
    });
    round_trip(&CloudComment {
        id: None,
        text: "Done.".to_owned(),
    });
    round_trip(&CloudComment {
        id: Some("T1.2".to_owned()),
        text: "Seen.".to_owned(),
    });
    round_trip(&BundleStored {
        saved: "refs/ignite/tickets/EQ1Q2.1".to_owned(),
        bytes: 1024,
    });
    round_trip(&CloudDigest {
        lines: vec![TranscriptLine {
            session: crate::ids::SessionId::new(session().as_str()).unwrap(),
            ticket: Some(ticket()),
            turn: 1,
            index: 0,
            kind: TranscriptKind::Assistant,
            text: "Reading the files.".to_owned(),
            at: Some(at(10.0)),
            call: None,
        }],
        model: Some("claude-sonnet-5-5".to_owned()),
    });
    round_trip(&CloudUsage {
        requests: vec![RequestUsage {
            request: "req_1".to_owned(),
            model: "claude-sonnet-5-5".to_owned(),
            at: at(12.0),
            input_tokens: 10,
            output_tokens: 20,
            cache_creation_input_tokens: 30,
            cache_read_input_tokens: 40,
        }],
    });
    round_trip(&UsageStored { stored: 1 });
    round_trip(&TranscriptStored { bytes: 4096 });
    round_trip(&CloudSessionRegister {
        ticket: ticket(),
        session: session(),
        tier: "light".to_owned(),
        routine: "trig_1".to_owned(),
        started_at: at(5.0),
    });
    round_trip(&CloudSessionRegistered {
        session: session(),
        accepted: true,
    });
    round_trip(&CloudRoutine {
        id: "trig_1".to_owned(),
        created_at: at(1.0),
        model: Some("claude-light-1".to_owned()),
        revision: Some("staging".to_owned()),
    });
    // A routine stored before the model was kept reads as one whose model is unknown.
    let old: CloudRoutine =
        serde_json::from_str(r#"{"id":"trig_1","created_at":"2026-01-01T00:00:00Z"}"#).unwrap();
    assert_eq!(old.model, None);
    assert_eq!(old.revision, None);
    assert_eq!(
        serde_json::to_string(&TokenScope::Report).unwrap(),
        "\"report\""
    );
    round_trip(&TokenScope::Work);
}

#[test]
fn routes_match_only_their_method_and_shape() {
    let scope = |method: &str, path: &str| cloud_route(method, path).map(|route| route.scope);
    assert_eq!(scope("POST", "/cloud/v1/exchange"), Some(None));
    assert_eq!(
        scope("GET", "/cloud/v1/tickets/EQ1Q2.1"),
        Some(Some(TokenScope::Work))
    );
    for path in ["/cloud/v1/tickets", "/cloud/v1/tells", "/cloud/v1/comments"] {
        assert_eq!(scope("POST", path), Some(Some(TokenScope::Work)), "{path}");
    }
    assert_eq!(
        scope("PUT", "/cloud/v1/transcript"),
        Some(Some(TokenScope::Report))
    );
    for (method, path) in [
        ("GET", "/cloud/v1/exchange"),
        ("GET", "/cloud/v1/tickets/"),
        ("GET", "/cloud/v1/tickets/a/b"),
        ("POST", "/cloud/v1/tickets/a"),
        ("GET", "/cloud/v1/attachments/a/b"),
        ("POST", "/cloud/v2/exchange"),
        ("POST", "/test/api/batch"),
        ("GET", "/cloud/v1"),
    ] {
        assert_eq!(cloud_route(method, path), None, "{method} {path}");
    }
}

#[test]
fn session_ids_have_the_launch_turns_shape() {
    for good in [
        "cse_01AbCdEfGhIjKlMnOpQr",
        "cse_0123456789012345678901234567890123456789",
    ] {
        assert!(CloudSessionId::new(good).is_ok(), "{good}");
    }
    for bad in [
        "cse_short",
        "cse_01234567890123456789012345678901234567890",
        "cse_01AbCdEfGhIjKlMnOp-r",
        "--help",
        "sess_01AbCdEfGhIjKlMnOpQr",
    ] {
        assert!(CloudSessionId::new(bad).is_err(), "{bad}");
    }
    assert_eq!(routine_setting("haiku"), "cloud.routines.haiku");
}
