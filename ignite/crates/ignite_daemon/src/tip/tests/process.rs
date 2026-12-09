//! A round as the internal verb `tip-round`: what it answers, how it remembers between rounds,
//! and the claims it renews while a batch runs.

use std::path::Path;
use std::time::Duration;

use ignite_core::protocol::client::Exit;
use ignite_core::protocol::emergency::{Emergency, EmergencyScope};
use ignite_core::traits::Clock;

use super::*;
use crate::server::Verb;
use crate::tip::round::RoundReply;

/// [`FakeWork`] whose runs each take `pause` of real time, as a batch that runs long does.
struct Slow {
    work: Arc<FakeWork>,
    pause: Duration,
}

impl TipWork for Slow {
    fn checks(&self, ctx: &Context, commit: &Commit, phase: ListingPhase) -> Result<TipSet> {
        self.work.checks(ctx, commit, phase)
    }

    fn run(
        &self,
        ctx: &Context,
        at: &Commit,
        checks: &[CheckName],
        rerun: bool,
        pre_move: bool,
    ) -> Vec<TipRun> {
        std::thread::sleep(self.pause);
        self.work.run(ctx, at, checks, rerun, pre_move)
    }

    fn landings(&self, ctx: &Context, from: &Commit, to: &Commit) -> Result<Vec<TipLanding>> {
        self.work.landings(ctx, from, to)
    }
}

/// A batch that runs longer than the renewal period has its claim asked for again while it runs,
/// and no more once the round has finished.
#[test]
fn a_running_batch_has_its_claim_renewed_until_it_finishes() {
    let world = World::new();
    let ctx = world.ctx("m-1");
    let tip = commit("bbbb000");
    world.land(&tip);
    world.work.set_checks(&tip, vec![check("a", 'a')]);
    let slow = Slow {
        work: world.work.clone(),
        pause: Duration::from_millis(400),
    };
    let mut verifier =
        TipVerifier::new(Arc::new(slow), "test").renewing_claims_every(Duration::from_millis(50));

    assert_eq!(verifier.verify(&ctx, &tip).unwrap(), TipOutcome::Verified);

    let asks = world.hub.tip_claim_asks();
    assert!(asks.len() >= 3, "the claim was renewed: {asks:?}");
    assert!(
        asks.iter()
            .all(|ask| ask.batch == 0 && ask.family == "unit")
    );
    assert_eq!(world.hub.tip_claims().len(), 1, "one batch was claimed");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(world.hub.tip_claim_asks().len(), asks.len());
}

/// The verb answers with the tip and how it ended, and a tip it settled is not due again for
/// the next verifier built over the same memory.
#[test]
fn a_round_answers_with_its_outcome_and_settles_the_tip_in_its_memory() {
    let world = World::new();
    let ctx = world.ctx("m-1");
    let tip = commit("bbbb000");
    world.land(&tip);
    world.work.set_checks(&tip, vec![check("a", 'a')]);
    let dir = ignite_core::test_files::temp_dir()
        .join(format!("ignite-tip-round-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let verb = TipRoundVerb::new(
        world.work.clone(),
        "test",
        "jarvis",
        Some(dir.join("daemon.db")),
    );
    assert!(verb.verifier().due(&ctx, &tip));

    let reply = verb.run(
        &ctx,
        &TipRoundVerb::request(&tip, Seq(7), Path::new("/repo")),
    );

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    let read: RoundReply = serde_json::from_value(reply.json.unwrap()).unwrap();
    assert_eq!(
        read,
        RoundReply {
            tip: tip.clone(),
            outcome: TipOutcome::Verified
        }
    );
    let after = verb.verifier();
    assert!(!after.due(&ctx, &tip));
    assert_eq!(after.since(), Seq(7));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A request without a commit and a feed position is refused before anything runs.
#[test]
fn a_round_without_its_arguments_runs_nothing() {
    let world = World::new();
    let ctx = world.ctx("m-1");
    let verb = TipRoundVerb::new(world.work.clone(), "test", "jarvis", None);
    let mut request = TipRoundVerb::request(&commit("bbbb000"), Seq(0), Path::new("/repo"));
    request.args.pop();
    let reply = verb.run(&ctx, &request);
    assert_ne!(reply.exit, Exit::Success);
    assert!(world.work.runs().is_empty());
}

#[test]
fn the_tip_verifier_obeys_fleet_notices_without_a_restart() {
    use ignite_core::fleet::{FleetNotice, MachineState};

    let world = World::new();
    let ctx = world.ctx("m-1");
    let tip = commit("bbbb000");
    world.land(&tip);
    world.work.set_checks(&tip, vec![check("a", 'a')]);
    let path = ignite_core::test_files::temp_dir().join("daemon.db");
    let pool = crate::pool::Pool::new(ignite_store::local::open(&path).unwrap());
    let mut verifier = world
        .verifier()
        .with_memory(ignite_store::local::open(&path).unwrap());

    let mut notice = FleetNotice {
        version: 1,
        state: MachineState::Off,
        ..FleetNotice::default()
    };
    crate::fleet_notice::store(&pool, &notice).unwrap();
    assert!(verifier.round(&ctx, 0).unwrap().is_none());
    assert!(world.hub.tip_claim_asks().is_empty());

    notice.state = MachineState::Active;
    notice.version += 1;
    crate::fleet_notice::store(&pool, &notice).unwrap();
    assert_eq!(
        verifier.round(&ctx, 0).unwrap(),
        Some((tip, TipOutcome::Verified))
    );
    assert_eq!(world.hub.tip_claims().len(), 1);
}

/// An emergency of `scope`, declared now from another machine.
fn declared(world: &World, scope: EmergencyScope) -> Emergency {
    Emergency {
        ticket: ticket("TINC1"),
        session: SessionId::new("local_ic").unwrap(),
        machine: MachineId::new("m-2").unwrap(),
        declared_at: world.clock.now(),
        renewed_at: world.clock.now(),
        scope,
        allowed: Vec::new(),
        until_master_holds: None,
    }
}

/// A full emergency pauses heavy work, so the tip loop starts no round while one is in force,
/// and starts one at the next turn once it ends. A landings-only emergency leaves the loop
/// alone, since verifying the tip is what ends a landings freeze. During an incident the daemon
/// once started tip rounds minutes after a full emergency was declared.
#[test]
fn the_tip_loop_starts_no_round_during_a_full_emergency() {
    let world = World::new();
    let ctx = world.ctx("m-1");
    let tip = commit("bbbb000");
    world.land(&tip);
    world.work.set_checks(&tip, vec![check("a", 'a')]);
    let emergencies = Arc::new(crate::emergency::Emergencies::new(
        world.clock.clone(),
        None,
    ));
    emergencies.heard(Some(declared(&world, EmergencyScope::All)));
    let mut server =
        crate::server::Server::new(ctx.clone(), crate::server::Registry::default(), None).unwrap();
    server.enforce_emergency(emergencies.clone());
    let verb = TipRoundVerb::new(world.work.clone(), "test", "jarvis", None);
    let mut tips = TipLoop::new(Arc::new(server), Arc::new(verb));

    assert_eq!(tips.turn(&ctx, 0).unwrap(), None);
    assert!(world.work.runs().is_empty());
    assert!(world.hub.tip_claim_asks().is_empty());

    emergencies.heard(Some(declared(&world, EmergencyScope::Landings)));
    assert_eq!(
        tips.turn(&ctx, 0).unwrap(),
        Some((tip, TipOutcome::Verified))
    );
}
