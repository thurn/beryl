use std::path::PathBuf;

use super::*;
use ignite_core::config::Config;
use ignite_core::fakes::{FakeBuilds, FakeClock, FakeGit, FakeHub, FakeLauncher};
use ignite_core::ids::MachineId;
use ignite_core::protocol::emergency::EMERGENCY_LASTS_S;
use ignite_core::traits::Hub as _;

use crate::server::{Registry, Server};

fn emergency(at: Timestamp) -> Emergency {
    Emergency {
        ticket: TicketId::new("TJUS1").unwrap(),
        session: SessionId::new("local_j").unwrap(),
        machine: MachineId::new("m-2").unwrap(),
        declared_at: at,
        renewed_at: at,
        scope: EmergencyScope::All,
        allowed: vec![Allowance {
            ticket: TicketId::new("TWORK").unwrap(),
            verb: Some("land".to_owned()),
        }],
        until_master_holds: None,
    }
}

fn session(name: &str) -> SessionId {
    SessionId::new(name).unwrap()
}

fn ticket(name: &str) -> TicketId {
    TicketId::new(name).unwrap()
}

fn clock() -> Arc<FakeClock> {
    Arc::new(FakeClock::new(Timestamp::EPOCH))
}

#[test]
fn heavy_verbs_refuse_with_their_own_exit_code_and_reading_verbs_do_not() {
    let emergencies = Emergencies::new(clock(), None);
    let worker = session("local_w");
    assert!(emergencies.refusal("test", Some(&worker), None).is_none());

    emergencies.heard(Some(emergency(Timestamp::EPOCH)));
    let refused = refusal_reply(&emergencies.refusal("test", Some(&worker), None).unwrap());
    assert_eq!(refused.exit, Exit::Paused);
    assert!(refused.text.contains("TJUS1"), "{}", refused.text);
    assert!(
        refused.text.contains("ignite wait emergency"),
        "{}",
        refused.text
    );
    for verb in ["status", "ticket", "wait", "guide", "sync", "why"] {
        assert!(
            emergencies.refusal(verb, Some(&worker), None).is_none(),
            "{verb}"
        );
    }

    emergencies.heard(None);
    assert!(emergencies.refusal("test", Some(&worker), None).is_none());
}

#[test]
fn the_declaring_session_its_ticket_and_allowed_tickets_can_run_heavy_verbs() {
    let emergencies = Emergencies::new(clock(), None);
    emergencies.heard(Some(emergency(Timestamp::EPOCH)));
    let worker = session("local_w");
    assert!(
        emergencies
            .refusal("land", Some(&session("local_j")), None)
            .is_none()
    );
    // A caller without a session can work in the emergency ticket's tree.
    assert!(
        emergencies
            .refusal("land", None, Some(&ticket("TJUS1")))
            .is_none()
    );
    assert!(
        emergencies
            .refusal("land", Some(&worker), Some(&ticket("TWORK")))
            .is_none()
    );
    assert!(
        emergencies
            .refusal("test", Some(&worker), Some(&ticket("TWORK")))
            .is_some()
    );
    assert!(
        emergencies
            .refusal("start", Some(&worker), Some(&ticket("TOTHR")))
            .is_some()
    );
}

#[test]
fn an_emergency_nobody_renews_lapses_on_the_daemon_too() {
    let clock = clock();
    let emergencies = Emergencies::new(clock.clone(), None);
    emergencies.heard(Some(emergency(Timestamp::EPOCH)));
    clock.set(Timestamp::EPOCH.plus_seconds(EMERGENCY_LASTS_S - 1.0));
    assert!(emergencies.refusal("check", None, None).is_some());
    clock.set(Timestamp::EPOCH.plus_seconds(EMERGENCY_LASTS_S));
    assert!(emergencies.refusal("check", None, None).is_none());
    assert!(emergencies.lines().is_empty());
}

#[test]
fn a_local_clear_lifts_only_that_emergency_and_outlives_a_restart() {
    let dir = ignite_core::test_files::temp_dir()
        .join(format!("ignite-emergency-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("daemon.db");
    let _ = std::fs::remove_file(&path);
    let open = || ignite_store::local::open(&path).unwrap();
    let emergencies = Emergencies::new(clock(), Some(open()));
    emergencies.heard(Some(emergency(Timestamp::EPOCH)));
    drop(emergencies);

    // A restarted daemon enforces what it heard before, even before the hub answers.
    let restarted = Emergencies::new(clock(), Some(open()));
    assert!(restarted.refusal("land", None, None).is_some());
    assert_eq!(restarted.clear_locally().unwrap().ticket, ticket("TJUS1"));
    assert!(restarted.refusal("land", None, None).is_none());
    assert!(
        restarted
            .lines()
            .iter()
            .any(|l| l.contains("clear --local"))
    );
    drop(restarted);

    let again = Emergencies::new(clock(), Some(open()));
    assert!(again.refusal("land", None, None).is_none());
    // Renewing the same emergency keeps it lifted; a new declaration is enforced again.
    let mut renewed = emergency(Timestamp::EPOCH);
    renewed.renewed_at = Timestamp::EPOCH.plus_seconds(60.0);
    again.heard(Some(renewed));
    assert!(again.refusal("land", None, None).is_none());
    again.heard(Some(emergency(Timestamp::EPOCH.plus_seconds(120.0))));
    assert!(again.refusal("land", None, None).is_some());
    drop(again);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn status_and_doctor_show_the_emergency_with_its_age_and_owner() {
    let clock = clock();
    let emergencies = Arc::new(Emergencies::new(clock.clone(), None));
    assert!(EmergencySection(emergencies.clone()).lines().is_empty());
    assert!(emergencies.finding().is_none());

    emergencies.heard(Some(emergency(Timestamp::EPOCH)));
    clock.set(Timestamp::EPOCH.plus_seconds(25.0 * 60.0));
    let lines = EmergencySection(emergencies.clone()).lines();
    assert!(
        lines[0].starts_with("TJUS1, declared by local_j on m-2 25 min ago"),
        "{lines:?}"
    );
    assert!(
        lines[0].contains("pauses heavy verbs and worker hand-offs"),
        "{lines:?}"
    );
    assert!(lines[0].contains("lapses in 1 h 35 min"), "{lines:?}");
    assert_eq!(lines[1], "allowed TWORK (land)");
    let finding = emergencies.finding().unwrap();
    assert!(finding.warning);
    assert!(
        finding.line().contains("ignite emergency clear --local"),
        "{}",
        finding.line()
    );
}

#[test]
fn waiting_returns_the_all_clear_once_the_emergency_ends() {
    let emergencies = Emergencies::new(clock(), None);
    let never = || false;
    assert_eq!(emergencies.wait(60, &never).exit, Exit::Success);
    emergencies.heard(Some(emergency(Timestamp::EPOCH)));
    // The fake clock never moves, so a wait of no seconds runs out at once.
    let still = emergencies.wait(0, &never);
    assert_eq!(still.exit, Exit::Running);
    assert!(
        still.text.contains("ignite wait emergency"),
        "{}",
        still.text
    );
    let left = || true;
    assert_eq!(emergencies.wait(60, &left).exit, Exit::Running);
}

/// A heavy verb that always succeeds.
struct Heavy(&'static str);

impl Verb for Heavy {
    fn name(&self) -> &'static str {
        self.0
    }

    fn needs_the_tree_lease(&self) -> bool {
        false
    }

    fn run(&self, _ctx: &Context, _req: &Request) -> Reply {
        Reply::text(Exit::Success, "ran")
    }
}

#[test]
fn a_landing_freeze_refusal_is_carried_into_the_release_until_land_can_run() {
    use crate::claim::{ReleaseVerb, StartVerb, fakes::World};
    use ignite_core::protocol::hub::ReleaseCause;
    use ignite_store::local::{self, rows};

    const WORKER: &str = "local_worker";
    let path = ignite_core::test_files::temp_dir().join(format!(
        "ignite-claim-landing-freeze-{}.db",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let world = World::with_db(local::open(&path).unwrap());
    let db = Arc::new(Mutex::new(local::open(&path).unwrap()));
    let emergencies = Arc::new(Emergencies::new(world.clock.clone(), None));
    let freeze = Emergency {
        ticket: ticket("TJUS1"),
        session: session("local_j"),
        machine: MachineId::new("m-2").unwrap(),
        declared_at: world.ctx.clock.now(),
        renewed_at: world.ctx.clock.now(),
        scope: EmergencyScope::Landings,
        allowed: Vec::new(),
        until_master_holds: None,
    };
    let mut registry = Registry::default();
    registry.register(Box::new(Heavy("land")));
    registry.register(Box::new(StartVerb(world.claims.clone())));
    registry.register(Box::new(ReleaseVerb(world.claims.clone())));
    let mut server = Server::new(world.ctx.clone(), registry, Some(db.clone())).unwrap();
    server.enforce_emergency(emergencies.clone());
    let work = "Tq.48";
    world
        .desk
        .add(crate::claim::fakes::ticket(work, "Ready to land", ""));
    for (retry, cause) in [
        (false, ReleaseCause::LandingFreeze),
        (true, ReleaseCause::GaveUp),
    ] {
        let start = world.request("start", &[work], "/repo", WORKER);
        let started = server.handle(&start);
        assert_eq!(started.exit, Exit::Success, "{}", started.text);
        let tree = lock(&world.desk.claims).last().unwrap().tree.to_string();
        let cwd = format!("/trees/{tree}");
        trees::upsert(
            &lock(&db),
            &rows::Tree {
                id: tree.clone(),
                path: cwd.clone(),
                kind: "ticket".to_owned(),
                state: trees::State::Leased.as_str().to_owned(),
                ticket: Some(work.to_owned()),
                session: Some(WORKER.to_owned()),
                branch: None,
                leased_at: None,
                built_commit: None,
                last_used: None,
                owner: None,
                landing_refused_by_freeze: false,
            },
        )
        .unwrap();
        emergencies.heard(Some(freeze.clone()));
        let land = world.request("land", &[], &cwd, WORKER);
        assert_eq!(server.handle(&land).exit, Exit::Paused);
        if retry {
            let mut allowed = freeze.clone();
            allowed.allowed.push(Allowance {
                ticket: ticket(work),
                verb: Some("land".to_owned()),
            });
            emergencies.heard(Some(allowed));
            assert_eq!(server.handle(&land).exit, Exit::Success);
        }
        let release = world.request("release", &["-m", "Work saved."], &cwd, WORKER);
        let reply = server.handle(&release);
        assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
        assert_eq!(lock(&world.desk.releases).last().unwrap().cause, cause);
        trees::release(&lock(&db), &tree, None, "t").unwrap();
    }
    drop(server);
    drop(db);
    drop(world);
    std::fs::remove_file(&path).unwrap();
}

/// `ignite land` as a cloud session runs it: it asks the hub whether an emergency refuses the
/// landing, as `Landing::refuse_if_frozen` does, and lands when none does.
struct HubCheckedLand(Arc<Mutex<Connection>>);

impl Verb for HubCheckedLand {
    fn name(&self) -> &'static str {
        "land"
    }

    fn run(&self, ctx: &Context, req: &Request) -> Reply {
        let tree = ctx.tree.clone().expect("the landing runs in a tree");
        let row = trees::get(&lock(&self.0), tree.as_str()).unwrap().unwrap();
        let ticket = TicketId::new(row.ticket.unwrap()).unwrap();
        let session = req.session.as_ref().unwrap();
        match refusing_landing(ctx, Some(&self.0), &tree, session, &ticket) {
            PushCheck::Refused(emergency) => refusal_reply(&emergency),
            PushCheck::Clear(_) => Reply::text(Exit::Success, "landed"),
            PushCheck::Unknown(error) => Reply::text(Exit::Unreachable, error),
        }
    }
}

/// A cloud session hears no heartbeat, so its server has no `Emergencies` and learns of a
/// freeze only from the hub. During a landings freeze, cloud sessions whose `ignite land` was
/// refused released finished work with an ordinary cause, and the hub offered it to the next
/// cloud session during the same freeze. The refusal the hub reports must reach the release.
#[test]
fn a_cloud_landing_refused_by_the_hubs_freeze_releases_as_a_landing_freeze() {
    use crate::claim::{ReleaseVerb, StartVerb, fakes::World};
    use ignite_core::protocol::emergency::EmergencyChange;
    use ignite_core::protocol::hub::ReleaseCause;
    use ignite_core::traits::Hub as _;
    use ignite_store::local::{self, rows};

    const WORKER: &str = "local_cloud";
    let path = ignite_core::test_files::temp_dir().join(format!(
        "ignite-cloud-landing-freeze-{}.db",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let world = World::with_db(local::open(&path).unwrap());
    let db = Arc::new(Mutex::new(local::open(&path).unwrap()));
    let declare = EmergencyChange::Declare {
        ticket: ticket("TJUS1"),
        session: session("local_j"),
        machine: MachineId::new("m-2").unwrap(),
        scope: EmergencyScope::Landings,
    };
    world.hub.emergency(&declare).unwrap();
    let mut registry = Registry::default();
    registry.register(Box::new(HubCheckedLand(db.clone())));
    registry.register(Box::new(StartVerb(world.claims.clone())));
    registry.register(Box::new(ReleaseVerb(world.claims.clone())));
    let server = Server::new(world.ctx.clone(), registry, Some(db.clone())).unwrap();
    let work = "Tq.49";
    world
        .desk
        .add(crate::claim::fakes::ticket(work, "Ready to land", ""));
    let start = world.request("start", &[work], "/repo", WORKER);
    let started = server.handle(&start);
    assert_eq!(started.exit, Exit::Success, "{}", started.text);
    let tree = lock(&world.desk.claims).last().unwrap().tree.to_string();
    let cwd = format!("/trees/{tree}");
    trees::upsert(
        &lock(&db),
        &rows::Tree {
            id: tree.clone(),
            path: cwd.clone(),
            kind: "ticket".to_owned(),
            state: trees::State::Leased.as_str().to_owned(),
            ticket: Some(work.to_owned()),
            session: Some(WORKER.to_owned()),
            branch: None,
            leased_at: None,
            built_commit: None,
            last_used: None,
            owner: None,
            landing_refused_by_freeze: false,
        },
    )
    .unwrap();

    let land = world.request("land", &[], &cwd, WORKER);
    let refused = server.handle(&land);
    assert_eq!(refused.exit, Exit::Paused, "{}", refused.text);
    let release = world.request("release", &["-m", "Work saved."], &cwd, WORKER);
    let reply = server.handle(&release);
    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert_eq!(
        lock(&world.desk.releases).last().unwrap().cause,
        ReleaseCause::LandingFreeze
    );
    drop(server);
    drop(db);
    drop(world);
    std::fs::remove_file(&path).unwrap();
}

fn context(hub: Arc<FakeHub>) -> Context {
    let text = r#"
        [repository]
        remote = "origin"
        staging = "staging"
        master = "master"
        trees = "trees"
        checks = "checks"
        [hub]
        url = "http://localhost:1"
        project = "test"
        [gate]
        threshold = 0.01
        cap = 10
        [machine.local]
        ticket_trees = 1
        landing_trees = 1
    "#;
    Context {
        config: Config::parse("ignite.toml", text).unwrap(),
        repo: PathBuf::from("/repo"),
        machine: MachineId::new("m-1").unwrap(),
        clock: clock(),
        hub,
        git: Arc::new(FakeGit::default()),
        launcher: Arc::new(FakeLauncher::default()),
        builds: Arc::new(FakeBuilds::default()),
        session: None,
        tree: None,
    }
}

fn request(verb: &str, args: &[&str], session: &str) -> Request {
    Request {
        verb: verb.to_owned(),
        args: args.iter().map(|s| (*s).to_owned()).collect(),
        cwd: PathBuf::from("/repo"),
        session: Some(SessionId::new(session).unwrap()),
        wait_s: 1,
        pid: None,
    }
}

/// `ignite wait emergency` with no wait, since the fake clock never moves.
fn waiting() -> Request {
    let mut req = request("wait", &["emergency"], "local_w");
    req.wait_s = 0;
    req
}

#[test]
fn the_server_refuses_a_heavy_verb_until_every_machine_resumes() {
    let hub = Arc::new(FakeHub::default());
    let emergencies = Arc::new(Emergencies::new(clock(), None));
    let mut registry = Registry::default();
    registry.register(Box::new(Heavy("test")));
    registry.register(Box::new(EmergencyVerb(emergencies.clone())));
    let mut server = Server::new(context(hub.clone()), registry, None).unwrap();
    server.enforce_emergency(emergencies.clone());

    let declared = server.handle(&request("emergency", &["declare", "TJUS1"], "local_j"));
    assert_eq!(declared.exit, Exit::Success, "{}", declared.text);
    assert_eq!(
        server.handle(&request("test", &["unit"], "local_w")).exit,
        Exit::Paused
    );
    assert_eq!(
        server.handle(&request("test", &["unit"], "local_j")).exit,
        Exit::Success
    );
    let waited = server.handle(&waiting());
    assert_eq!(waited.exit, Exit::Running, "{}", waited.text);

    // What `ignite emergency end` does here (see the headless dispatch tests), and what the next
    // heartbeat does on every other machine.
    emergencies.heard(None);
    assert_eq!(
        server.handle(&request("test", &["unit"], "local_w")).exit,
        Exit::Success
    );
    let waited = server.handle(&waiting());
    assert_eq!(waited.exit, Exit::Success, "{}", waited.text);
}

#[test]
fn a_local_clear_needs_the_declaring_session_or_the_named_ticket() {
    let hub = Arc::new(FakeHub::default());
    let emergencies = Arc::new(Emergencies::new(clock(), None));
    let verb = EmergencyVerb(emergencies.clone());
    let ctx = context(hub);
    let run = |session: &str, args: &[&str]| verb.run(&ctx, &request("emergency", args, session));
    assert_eq!(run("local_j", &["declare", "TJUS1"]).exit, Exit::Success);

    let refused = run("local_w", &["clear", "--local"]);
    assert_eq!(refused.exit, Exit::Usage, "{}", refused.text);
    assert!(refused.text.contains("TJUS1"), "{}", refused.text);
    assert!(emergencies.in_force().is_some());
    let named = run("local_w", &["clear", "--local", "--emergency", "TJUS1"]);
    assert_eq!(named.exit, Exit::Success, "{}", named.text);
    assert!(emergencies.in_force().is_none());

    // The declaring session lifts its own emergency without naming it.
    emergencies.heard(None);
    let fresh = Arc::new(Emergencies::new(clock(), None));
    let verb = EmergencyVerb(fresh.clone());
    let own = |args: &[&str]| verb.run(&ctx, &request("emergency", args, "local_j"));
    assert_eq!(own(&["declare", "TJUS1"]).exit, Exit::Success);
    assert_eq!(own(&["clear", "--local"]).exit, Exit::Success);
    assert!(fresh.in_force().is_none());
}

#[test]
fn a_landings_only_declaration_refuses_land_until_the_ticket_is_allowed() {
    let emergencies = Arc::new(Emergencies::new(clock(), None));
    let mut registry = Registry::default();
    for &verb in HEAVY_VERBS {
        registry.register(Box::new(Heavy(verb)));
    }
    registry.register(Box::new(EmergencyVerb(emergencies.clone())));
    let hub = Arc::new(FakeHub::default());
    let mut server = Server::new(context(hub.clone()), registry, None).unwrap();
    server.enforce_emergency(emergencies.clone());

    let declare = request(
        "emergency",
        &["declare", "TJUS1", "--landings-only"],
        "local_j",
    );
    let declared = server.handle(&declare);
    assert_eq!(declared.exit, Exit::Success, "{}", declared.text);
    assert!(declared.text.contains("landings only"), "{}", declared.text);
    assert_eq!(
        emergencies.in_force().unwrap().scope,
        EmergencyScope::Landings
    );
    assert!(emergencies.lines()[0].contains("pauses landings only"));
    assert!(
        emergencies
            .finding()
            .unwrap()
            .line()
            .contains("pauses landings only")
    );
    assert!(hub.pauses().is_empty());

    let refused = server.handle(&request("land", &[], "local_w"));
    assert_eq!(refused.exit.code(), 6, "{}", refused.text);
    for verb in ["start", "test", "check", "run", "rebuild", "audit"] {
        let reply = server.handle(&request(verb, &[], "local_w"));
        assert_eq!(reply.exit, Exit::Success, "{verb}: {}", reply.text);
    }
    assert_eq!(
        server.handle(&request("land", &[], "local_j")).exit,
        Exit::Success
    );

    let repair = ticket("TWORK");
    assert!(emergencies.refusal("land", None, Some(&repair)).is_some());
    let allowed = server.handle(&request(
        "emergency",
        &["allow", "TWORK", "land"],
        "local_j",
    ));
    assert_eq!(allowed.exit, Exit::Success, "{}", allowed.text);
    assert!(emergencies.refusal("land", None, Some(&repair)).is_none());
    assert!(
        emergencies
            .refusal("land", None, Some(&ticket("TJUS1")))
            .is_none()
    );
    assert!(
        emergencies
            .refusal("land", None, Some(&ticket("TOTHR")))
            .is_some()
    );
}

#[test]
fn a_cloud_session_waits_for_the_emergency_by_asking_the_hub() {
    let hub = Arc::new(FakeHub::default());
    let mut server = Server::new(context(hub.clone()), Registry::default(), None).unwrap();
    server.wait_for_emergency_at_hub();
    assert_eq!(server.handle(&waiting()).exit, Exit::Success);

    hub.emergency(&EmergencyChange::Declare {
        ticket: ticket("TJUS1"),
        session: session("local_j"),
        machine: MachineId::new("m-2").unwrap(),
        scope: EmergencyScope::All,
    })
    .unwrap();
    let waited = server.handle(&waiting());
    assert_eq!(waited.exit, Exit::Running, "{}", waited.text);
    assert!(waited.text.contains("TJUS1"), "{}", waited.text);

    hub.emergency(&EmergencyChange::End {
        session: Some(session("local_j")),
        ticket: Some(ticket("TJUS1")),
    })
    .unwrap();
    let waited = server.handle(&waiting());
    assert_eq!(waited.exit, Exit::Success, "{}", waited.text);
}
