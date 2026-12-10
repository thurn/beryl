//! `ignite close` on a tree that holds commits the integration branch lacks.

use ignite_core::protocol::client::{Exit, Reply};

use super::fakes::{World, id, ticket};
use super::{CloseVerb, StartVerb, lock};
use crate::server::Verb;

const WORKER: &str = "local_worker";

/// A world whose worker holds `Tq.48` in `tree-01`, which holds a fix that never landed, as a
/// tree resumed from an earlier worker's saved branch does.
fn holding_an_unlanded_fix() -> World {
    let world = World::new();
    world.desk.add(ticket("Tq.48", "Regression: pytest:a", ""));
    lock(&world.trees.saved).insert(id("Tq.48"), Vec::new());
    let req = world.request("start", &["Tq.48"], "/repo", WORKER);
    StartVerb(world.claims.clone()).run(&world.ctx, &req);
    lock(&world.trees.unlanded).insert(
        "tree-01".parse().unwrap(),
        vec!["8407db6 fix: sample store holds the token".to_owned()],
    );
    world
}

fn close(world: &World, args: &[&str]) -> Reply {
    let req = world.request("close", args, "/trees/tree-01", WORKER);
    CloseVerb(world.claims.clone()).run(&world.ctx, &req)
}

/// A worker once closed a regression ticket as "already fixed by" a commit that only its own
/// tree held, and the close deleted that fix with the saved branch.
#[test]
fn a_close_refuses_while_the_tree_holds_unlanded_commits() {
    let world = holding_an_unlanded_fix();

    let reply = close(&world, &["-m", "Already fixed by 8407db6."]);

    assert_eq!(reply.exit, Exit::Conflict, "{}", reply.text);
    assert!(
        reply.text.contains("8407db6 fix: sample store"),
        "{}",
        reply.text
    );
    assert!(reply.text.contains("ignite land"), "{}", reply.text);
    assert!(lock(&world.desk.closes).is_empty());
    assert!(lock(&world.trees.saved).contains_key(&id("Tq.48")));
}

#[test]
fn a_close_with_discard_deletes_the_unlanded_commits() {
    let world = holding_an_unlanded_fix();

    let reply = close(&world, &["-m", "Not needed.", "--discard"]);

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert_eq!(
        lock(&world.desk.closes)[0],
        (id("Tq.48"), "Not needed.".to_owned())
    );
    assert!(lock(&world.trees.saved).is_empty());
}
