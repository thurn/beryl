//! The daemon of a cloud session, which each `ignite` command in the container starts inside
//! its own process and stops when its verb ends (see [`Daemon::start_cloud`]).
//!
//! A container has no login service and keeps nothing between sessions, so this daemon
//! registers no machine and starts no background loop. It is the ephemeral machine
//! `cloud-<session>`, running Linux and every family that runs there except those
//! `[pool.cloud] skips` names. Its hub is the session's [`CloudHub`] and its one tree is the
//! container's checkout (see `crate::trees::checkout_only`). It serves the verbs a session
//! needs: `start`, `brief`, `release`, `tell`, the long verbs (`test`, `check`, `land`, `run`
//! and the rest), `why`, `sync` and `turn-ended`, which the repository's `Stop` hook calls at
//! the end of each turn (`cloud_turn`).
//! The long verbs run inside the daemon rather than in verb processes, since the daemon lasts
//! only as long as the command that started it. `check`, and a `land` that did not land, send
//! the ticket's committed work to the hub when they end (`crate::cloud_save`). Both refuse a
//! change that touches a path `[pool.cloud] refuse_paths` names (`crate::checks::deferred`).
//! Every long verb reports its progress to the hub while it runs (`crate::cloud_progress`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ignite_core::capacity::derive_for;
use ignite_core::config::Os;
use ignite_core::ids::MachineId;
use ignite_core::protocol::Class;
use ignite_core::protocol::cloud::{CLOUD_PREFIX, CloudSessionFile};
use ignite_core::time::SystemClock;
use ignite_core::traits::{Clock, Error, Git, Hub, Launcher, Result};
use ignite_git::GitCli;

use super::assemble::{self, Base};
use super::{Daemon, DaemonOptions, desk};
use crate::build::{BuildManager, BuildSettings};
use crate::checks::deferred::RefusedPathsVerb;
use crate::checks::verbs::WhyVerb;
use crate::claim::{BriefVerb, ClaimHook, Claims, CloseVerb, ReleaseVerb, TreeDesk};
use crate::cloud_hub::{CloudHub, CloudTellVerb};
use crate::cloud_preflight::CloudStartVerb;
use crate::cloud_progress::ProgressVerb;
use crate::cloud_save::{CloudSaver, SavingVerb};
use crate::cloud_trees::{CloudLandTrees, CloudTreeDesk, Repack};
use crate::doctor::{self, NativeHost};
use crate::hubclient::HubClient;
use crate::land::SyncVerb;
use crate::land::env::MachineTrees;
use crate::sched::{Limits, Scheduler};
use crate::server::{Context, Registry, Server};
use crate::supervise::SupervisedLauncher;
use crate::trees::{TreeConfig, Trees};

/// A cloud session's daemon, ready to serve its socket.
pub struct CloudDaemon {
    pub server: Arc<Server>,
    pub ctx: Context,
    pub options: DaemonOptions,
}

impl CloudDaemon {
    /// Serves the socket until the process ends.
    pub fn serve(&self, socket: &Path) -> std::io::Result<()> {
        crate::server::serve(&self.server, &socket.to_string_lossy())
    }
}

impl Daemon {
    /// Assembles the daemon of the cloud session saved in `session`, for the checkout
    /// `options.repo`. The machine's name, in `options.hostname`, is replaced by the session's
    /// machine, `cloud-<session>`.
    pub fn start_cloud(options: DaemonOptions, session: &CloudSessionFile) -> Result<CloudDaemon> {
        let (base, cloud) = read(options, session)?;
        let (scheduler, launcher, builds, trees) = machinery(&base)?;
        let (checks, landing, idle) = assemble::checking_with(
            &base,
            Arc::new(CloudLandTrees::new(MachineTrees {
                trees: trees.clone(),
            })),
            &trees,
            Arc::new(crate::land::express::SchedulerLender(scheduler.clone())),
            |live| Box::new(live),
        )?;
        if let Some(mirror) = &base.config.hub.mirror {
            Repack::attach_outside(&checks, &trees, mirror.url.clone());
        }
        // The timing of each verb, and the waits of a landing, go to the hub as records, as a
        // fleet daemon's do. Without them the hub had no record of when a cloud landing's gate
        // started, as with one that reached `staging` during the emergency of 2026-12-04.
        crate::steps::waited::send_to(
            crate::cache::ResultCache::new(
                base.open()?,
                base.hub.clone(),
                base.machine.clone(),
                base.clock.clone(),
            )
            .verb_records(base.options.version.clone()),
        );
        let ctx = Context {
            config: base.config.clone(),
            repo: base.options.repo.clone(),
            machine: base.machine.clone(),
            clock: base.clock.clone(),
            hub: base.hub.clone(),
            git: base.git.clone(),
            launcher,
            builds,
            session: None,
            tree: None,
        };
        let staging = base.config.repository.staging.clone();
        let tree_desk = Arc::new(desk::TreeDeskOver::new(trees.clone(), &staging));
        let inner: Arc<dyn TreeDesk> = tree_desk.clone();
        let tell = CloudTellVerb(cloud.clone());
        let scratch = base.options.home.root.join("bundles");
        let saver = Arc::new(CloudSaver {
            trees: trees.clone(),
            hub: cloud.clone(),
            staging: staging.clone(),
            scratch: scratch.clone(),
        });
        let claims = Claims::new(
            base.clock.clone(),
            cloud.clone(),
            Arc::new(CloudTreeDesk {
                inner,
                trees: trees.clone(),
                hub: cloud,
                staging,
                scratch,
            }),
            base.open()?,
        )?;
        let mut registry = Registry::default();
        registry.register(Box::new(CloudStartVerb::for_trees(
            claims.clone(),
            base.live.clone(),
            trees.clone(),
        )));
        registry.register(Box::new(BriefVerb(claims.clone())));
        registry.register(Box::new(ReleaseVerb(claims.clone())));
        registry.register(Box::new(CloseVerb(claims.clone())));
        registry.register(Box::new(tell));
        for (verb, _) in assemble::long_verbs(&checks, &landing, &idle) {
            let verb = SavingVerb::wrap(RefusedPathsVerb::wrap(verb, &checks), &saver);
            registry.register(ProgressVerb::wrap(verb, saver.hub.clone()));
        }
        registry.register(Box::new(WhyVerb { checks }));
        registry.register(Box::new(SyncVerb { landing }));
        let own_server = Arc::new(std::sync::OnceLock::new());
        registry.register(Box::new(super::cloud_turn::CloudTurnEndedVerb {
            session: ignite_core::ids::SessionId::new(session.tokens.session.as_str())
                .map_err(|error| Error::Invalid(error.to_string()))?,
            trees: trees.clone(),
            claims: claims.clone(),
            server: own_server.clone(),
        }));
        let local = Arc::new(Mutex::new(base.open()?));
        let steps = crate::steps::global();
        let checkout = base.options.repo.clone();
        steps
            .measure_disk(move || crate::trees::volume_space(&checkout).map(|disk| disk.available));
        let mut server = Server::with_processes(ctx.clone(), registry, Some(local), steps, None)?;
        server.add_hook(Box::new(ClaimHook(claims.clone())));
        let server = Arc::new(server);
        claims.watch_commands(server.clone());
        let _ = tree_desk.handles.set(server.handles().clone());
        let _ = own_server.set(Arc::downgrade(&server));
        Ok(CloudDaemon {
            server,
            ctx,
            options: base.options,
        })
    }
}

/// The scheduler, the supervisor's launcher, builds, and the trees.
type Machinery = (Arc<Scheduler>, Arc<dyn Launcher>, Arc<BuildManager>, Trees);

/// The [`Machinery`] of a cloud session, whose one tree is the checkout.
fn machinery(base: &Base) -> Result<Machinery> {
    let scheduler = Arc::new(Scheduler::new(
        base.limits.clone(),
        base.clock.clone(),
        Arc::new(ignite_os::hostcpu::HostMeter::new()),
    ));
    Scheduler::sample_every(&scheduler);
    let supervised = Arc::new(
        SupervisedLauncher::new(&base.options.ignite, base.options.home.root.join("runs"))
            .with_scheduler(scheduler.clone()),
    );
    let launcher: Arc<dyn Launcher> = supervised.clone();
    let builds = Arc::new(
        BuildManager::new(
            BuildSettings {
                manifest: base.live.clone(),
                checks: base.config.repository.checks.clone(),
                records: base.options.home.root.join("records"),
                cores: base.limits.max_per_command(),
                class: Class::Agent,
                ignite: base.options.ignite.clone(),
                shims: base.options.home.root.join("shims"),
            },
            launcher.clone(),
            base.git.clone(),
            Arc::new(crate::build::DirectoryTrees {
                db: Arc::new(Mutex::new(base.open()?)),
            }),
        )
        .with_store(base.open()?)
        .with_room_outputs(
            base.config
                .pool
                .cloud
                .as_ref()
                .map_or_else(Default::default, |cloud| cloud.reclaim.clone()),
        ),
    );
    let ceiling = base
        .config
        .pool
        .cloud
        .as_ref()
        .and_then(|cloud| cloud.tree_ceiling_gb)
        .unwrap_or(ignite_core::fleet::DEFAULT_TREE_CEILING_GB);
    // A container hears no fleet notice from the hub, so the ceiling the build waits and
    // cleans by comes from `[pool.cloud]` (see `CloudPool::tree_ceiling_gb`). Always write it
    // so a stale ceiling left in the local database cannot survive a config change.
    apply_cloud_tree_ceiling(&base.open()?, ceiling)?;
    let config = TreeConfig::checkout_only(&base.options.repo, &base.config, &base.manifest);
    let trees = Trees::new(config, base.open()?, base.clock.clone(), builds.clone())
        .with_tree_records(
            base.machine.clone(),
            base.options.version.clone(),
            Some(base.hub.clone()),
        );
    builds.attach_trees(&trees);
    supervised.attach_trees(&trees);
    trees.adopt_checkout()?;
    if let Some(mirror) = &base.config.hub.mirror {
        Repack::attach(
            &builds,
            &trees,
            mirror.url.clone(),
            repack_paths(&base.config),
        );
    }
    Ok((scheduler, launcher, builds, trees))
}

/// Writes `ceiling` as the cloud session's tree ceiling in the local database's fleet notice.
fn apply_cloud_tree_ceiling(conn: &rusqlite::Connection, ceiling: u32) -> Result<()> {
    let mut notice = crate::fleet_notice::read(conn).unwrap_or_default();
    notice.trees.tree_ceiling_gb = ceiling;
    crate::fleet_notice::write(conn, &notice)
        .map_err(|error| Error::Io(format!("the cloud tree ceiling: {error}")))
}

/// `[pool.cloud] repack_paths`: the paths whose change makes a newer build pack worth taking,
/// and whose workspace's target directory an unpack short of disk never leaves out.
fn repack_paths(config: &ignite_core::config::Config) -> Vec<String> {
    config
        .pool
        .cloud
        .as_ref()
        .map(|cloud| cloud.repack_paths.clone())
        .unwrap_or_default()
}

/// What the cloud session's daemon is: the configuration, the session's machine (Linux, with
/// every Linux family that `[pool.cloud] skips` leaves in), and the session's hub, which is
/// returned beside it too. Nothing is registered with the hub.
fn read(mut options: DaemonOptions, session: &CloudSessionFile) -> Result<(Base, Arc<CloudHub>)> {
    let repo = options.repo.clone();
    let mut config = super::read_config(&repo)?;
    let git: Arc<dyn Git> = Arc::new(GitCli {
        repo: repo.clone(),
        remote: config.repository.remote.clone(),
    });
    // A container's one checkout may sit on an older saved commit whose `ignite.toml` predates
    // newer `[pool.cloud]` skips, `refuse_paths` or ceilings, so overlay the cloud table from
    // the last-fetched `staging` (or `green`) without making a network call here.
    if let Some(tip) = crate::manifests::cloud_tip_config(git.as_ref(), &config.repository, false)
        && tip.pool.cloud.is_some()
    {
        config.pool.cloud = tip.pool.cloud;
    }
    let manifest = super::read_manifest(&repo, &config).map_err(Error::Invalid)?;
    let machine = MachineId::new(session.tokens.machine.as_str())
        .map_err(|error| Error::Invalid(error.to_string()))?;
    let declared = config
        .cloud_machine(machine.as_str(), &manifest)
        .ok_or_else(|| {
            Error::Invalid(
                "ignite.toml has no [pool.cloud], so no cloud session can run".to_owned(),
            )
        })?;
    // Measured as the host it runs on, which is Linux in a container and the developer's own
    // system in a test.
    let facts = doctor::machine_facts(&NativeHost, Os::current().unwrap_or(Os::Linux));
    options.home.create()?;
    machine.as_str().clone_into(&mut options.hostname);
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let cloud = Arc::new(CloudHub::new(session.clone(), clock.clone()));
    // Nothing may reach the hub's private API. A part of the daemon that still asks it through
    // this client asks a path the cloud listener does not serve, which answers 404 at once.
    let mut client = HubClient::with_base(
        format!(
            "{}{CLOUD_PREFIX}/private",
            session.listener.trim_end_matches('/')
        ),
        "",
        machine.as_str(),
    );
    client.retries = 0;
    client.restart_window = std::time::Duration::ZERO;
    let hub: Arc<dyn Hub> = cloud.clone();
    let derived = derive_for(&facts, &declared);
    let limits = Limits::for_machine(&config, &declared, &manifest, &facts, &derived);
    let base = Base {
        options,
        config,
        live: manifest.clone().into(),
        manifest,
        declared,
        derived,
        facts,
        os: Os::Linux,
        machine,
        token: String::new(),
        clock,
        client: Arc::new(client),
        hub,
        git,
        limits,
        cloud: Some(cloud.clone()),
    };
    Ok((base, cloud))
}

/// The options of the daemon a cloud session's command starts in its process, for the checkout
/// `repo`, running the executable `ignite`.
pub fn cloud_options(repo: PathBuf, ignite: PathBuf, version: String) -> DaemonOptions {
    DaemonOptions {
        repo,
        home: crate::update::Home::from_env(),
        hostname: String::new(),
        ignite,
        version,
        feed_wait_s: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trees::ceiling_bytes;
    use ignite_core::capacity::BYTES_PER_GB;
    use ignite_core::config::Config;
    use ignite_core::fakes::{FakeClock, FakeGit, FakeLauncher};
    use ignite_core::fleet::DEFAULT_TREE_CEILING_GB;
    use ignite_core::manifest::Manifest;
    use ignite_core::time::Timestamp;

    #[test]
    fn cloud_tree_uses_configured_tree_ceiling_gb() {
        let dir = ignite_core::test_files::temp_dir()
            .join(format!("ignite-cloud-ceiling-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("daemon.db");
        let conn = ignite_store::local::open(&db_path).unwrap();

        // Seed a stale ceiling (such as 55 GB from an earlier config) and verify the cloud
        // daemon overwrites it with `[pool.cloud] tree_ceiling_gb = 40`.
        apply_cloud_tree_ceiling(&conn, 55).unwrap();
        let config = Config::parse(
            "ignite.toml",
            "[repository]\n\
             remote = \"origin\"\n\
             staging = \"staging\"\n\
             master = \"master\"\n\
             trees = \".worktrees\"\n\
             checks = \"checks\"\n\
             [hub]\n\
             url = \"http://127.0.0.1:1\"\n\
             project = \"demo\"\n\
             [gate]\n\
             threshold = 0.004\n\
             seconds = 60\n\
             [machine.m1]\n\
             os = \"linux\"\n\
             [pool.cloud]\n\
             launcher = \"m1\"\n\
             environment = \"env_1\"\n\
             repository = \"https://example.invalid/repo\"\n\
             launch_tier = \"haiku\"\n\
             tree_ceiling_gb = 40\n",
        )
        .unwrap();
        let ceiling = config
            .pool
            .cloud
            .as_ref()
            .and_then(|cloud| cloud.tree_ceiling_gb)
            .unwrap_or(DEFAULT_TREE_CEILING_GB);
        apply_cloud_tree_ceiling(&conn, ceiling).unwrap();

        let manifest = Manifest::default();
        let builds = Arc::new(BuildManager::new(
            BuildSettings {
                manifest: manifest.clone().into(),
                checks: PathBuf::from("checks"),
                records: dir.join("records"),
                cores: 4,
                class: Class::Agent,
                ignite: PathBuf::from("ignite"),
                shims: dir.join("shims"),
            },
            Arc::new(FakeLauncher::default()),
            Arc::new(FakeGit::default()),
            Arc::new(crate::build::DirectoryTrees {
                db: Arc::new(Mutex::new(ignite_store::local::open(&db_path).unwrap())),
            }),
        ));
        let trees = Trees::new(
            TreeConfig::checkout_only(&dir, &config, &manifest),
            ignite_store::local::open(&db_path).unwrap(),
            Arc::new(FakeClock::new(Timestamp::from_millis(1_000))),
            builds,
        );

        let (_, settings) = trees.build_volume();
        assert_eq!(settings.tree_ceiling_gb, 40);
        assert_eq!(ceiling_bytes(&settings), 40 * BYTES_PER_GB);

        // When `tree_ceiling_gb` is removed from `[pool.cloud]`, the default is restored.
        apply_cloud_tree_ceiling(&conn, DEFAULT_TREE_CEILING_GB).unwrap();
        let (_, reset) = trees.build_volume();
        assert_eq!(reset.tree_ceiling_gb, DEFAULT_TREE_CEILING_GB);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
