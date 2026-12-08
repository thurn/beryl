//! A cloud session refuses to check or land a change that touches a path
//! `[pool.cloud] refuse_paths` names, since the families that check those paths are skipped in a
//! container, and lets every other change through.

use super::*;

use ignite_core::config::CloudPool;
use ignite_core::protocol::client::Reply;

use crate::checks::deferred::RefusedPathsVerb;

/// A `land` that always lands.
struct Lands;

impl Verb for Lands {
    fn name(&self) -> &'static str {
        "land"
    }

    fn run(&self, _ctx: &Context, _req: &Request) -> Reply {
        Reply::text(Exit::Success, "landed")
    }
}

fn cloud() -> CloudPool {
    CloudPool {
        launcher: "local".to_owned(),
        environment: "env".to_owned(),
        repository: "https://example.com/repository".to_owned(),
        skips: BTreeMap::new(),
        refuse_paths: vec!["client/**".to_owned(), "data/client/**".to_owned()],
        offers: Vec::new(),
        cores: 4,
        tree_ceiling_gb: None,
        repack_paths: Vec::new(),
        reclaim: BTreeMap::new(),
        outside_reclaim: BTreeMap::new(),
        launch_tier: "light".to_owned(),
        program: "claude".to_owned(),
        listener: None,
        delegates: BTreeMap::new(),
        codex: None,
    }
}

/// Runs the wrapped `land` in a cloud session's tree whose change is `changed`.
fn land(changed: &[&str]) -> Reply {
    let mut world = world(MANIFEST, changed, FakeHistory::default());
    world.ctx.config.pool.cloud = Some(cloud());
    world.ctx.tree = Some(TreeId::new("tree-01").unwrap());
    let verb = RefusedPathsVerb::wrap(Box::new(Lands), &world.checks);
    let request = Request {
        verb: "land".to_owned(),
        args: Vec::new(),
        cwd: world.dir.clone(),
        session: None,
        wait_s: 1,
        pid: None,
    };
    verb.run(&world.ctx, &request)
}

#[test]
fn a_cloud_land_of_a_change_to_a_refused_path_exits_1_with_the_release_instruction() {
    let reply = land(&["engine/crates/a/src/lib.rs", "client/app/src/x.rs"]);
    assert_eq!(reply.exit, Exit::Usage, "{}", reply.text);
    assert!(reply.text.contains("client/app/src/x.rs"), "{}", reply.text);
    assert!(!reply.text.contains("engine/crates"), "{}", reply.text);
    assert!(
        reply.text.contains("ignite release --needs macos"),
        "{}",
        reply.text
    );
}

#[test]
fn a_cloud_land_of_a_change_elsewhere_proceeds() {
    let reply = land(&["engine/crates/a/src/lib.rs"]);
    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
}
