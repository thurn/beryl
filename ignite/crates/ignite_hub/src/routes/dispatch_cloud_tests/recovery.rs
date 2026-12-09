use super::*;
use crate::routes::dispatch::{CloudWorker, claim_for_cloud};

#[test]
fn startup_release_matches_its_launch_revokes_credentials_and_preserves_a_claim() {
    let mut conn = hub_with_cloud();
    add_codex(&mut conn, ignite_core::config::CODEX_CLIENT_VERSION);
    let ticket = ticket(&mut conn, "engine work", &[], "engine/src/rules.rs");
    let start_launch = |conn: &mut Connection, thread, offset| {
        let (_, reply) = private_call(
            conn,
            "/fleet/cloud/launch",
            &json!({"ticket": ticket, "provider": "codex"}),
            at(offset),
        );
        assert_eq!(reply["ticket"], ticket.as_str(), "{reply}");
        let reserved = ask_offering(conn, &["codex"], at(offset + 1.0));
        let (status, launch) = private_call(
            conn,
            "/cloud/launches",
            &json!({"ticket": ticket, "provider": "codex", "session": thread,
                   "reservation": reserved["code"]}),
            at(offset + 2.0),
        );
        assert_eq!(status, 200);
        hub::cloud_tokens::exchange(conn, launch["code"].as_str().unwrap(), at(offset + 3.0))
            .unwrap()
            .unwrap()
    };
    let release = |conn: &mut Connection, session, now| {
        let (status, reply) = private_call(
            conn,
            "/cloud/sessions/release",
            &json!({"ticket": ticket, "session": session, "reason": "executor stopped",
                   "reservation_only": true}),
            now,
        );
        assert_eq!(status, 200, "{reply}");
        reply["released"].as_bool().unwrap()
    };

    let old = start_launch(&mut conn, THREAD, 1.0);
    assert!(!release(&mut conn, OTHER_THREAD, at(5.0)));
    assert!(release(&mut conn, THREAD, at(6.0)));
    let next = start_launch(&mut conn, OTHER_THREAD, 7.0);
    assert!(!release(&mut conn, THREAD, at(11.0)));
    assert!(
        hub::cloud_tokens::verify(&conn, &old.work_token, at(11.0))
            .unwrap()
            .is_none()
    );

    let worker = CloudWorker {
        ticket: ticket.clone(),
        machine: format!("cloud-{OTHER_THREAD}").parse().unwrap(),
        session: OTHER_THREAD.parse().unwrap(),
    };
    let claimed = claim_for_cloud(&mut conn, &worker, "checkout".parse().unwrap(), at(12.0));
    assert_eq!(claimed.status, 200);
    assert!(!release(&mut conn, OTHER_THREAD, at(13.0)));
    assert!(
        hub::cloud_tokens::verify(&conn, &next.work_token, at(13.0))
            .unwrap()
            .is_some()
    );
    assert_eq!(
        claim_for_cloud(&mut conn, &worker, "checkout".parse().unwrap(), at(14.0)).status,
        200
    );
}
