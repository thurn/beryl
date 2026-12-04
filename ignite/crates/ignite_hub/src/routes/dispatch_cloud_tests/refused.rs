//! `[pool.cloud] refuse_paths`: the cloud is not offered, and the operator cannot launch there,
//! a ticket that names a file matching one, since the families that check those files are
//! skipped in a container. The fixture refuses `refused/**`.

use super::*;

#[test]
fn a_ticket_naming_a_refused_path_is_neither_dispatched_nor_launched_in_the_cloud() {
    let mut conn = hub_with_cloud();
    set_cloud(&mut conn, true, 2);
    let refused = ticket(&mut conn, "refused work", &[], "refused/src/view.rs");
    let reply = ask(&mut conn, "m-1", true, at(0.0));
    assert!(reply.get("ticket").is_none(), "{reply}");
    let (status, reply) = manual_launch(&mut conn, "thurn", &refused, at(1.0));
    assert_eq!(status, 409, "{reply}");
    assert!(
        reply.to_string().contains("refused/src/view.rs"),
        "{reply}"
    );
    // An engine ticket still reaches the cloud.
    let engine = ticket(&mut conn, "engine work", &[], "engine/src/lib.rs");
    let reply = ask(&mut conn, "m-1", true, at(2.0));
    assert_eq!(reply["ticket"], engine.as_str(), "{reply}");
}
