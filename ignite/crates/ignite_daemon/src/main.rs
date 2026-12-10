//! The daemon's entry point: reads `ignite.toml` and the check manifests, builds the real
//! implementation of every part (the scheduler, the supervisor, build trees, builds, the check
//! runner and its cache, landing, tip verification, idle work, claims and headless dispatch),
//! registers every verb with one [`Server`] and serves the machine's socket.
//!
//! [`Daemon::start`] does the assembly from [`DaemonOptions`], so a test can run two daemons in
//! one process, each with its own home folder and machine. [`run_daemon`], the hidden
//! `ignite daemon` subcommand, takes the machine's lock and fills the options from the
//! environment.
//!
//! The hub's machine runs the hub as a login service of its own, [`run_hub`] (`ignite hub`):
//! when `IGNITE_HUB_LISTEN` names an address, such as `127.0.0.1:7345`, it serves the hub's
//! database `hub/hub.db` in the home folder there, and `IGNITE_HUB_PUBLIC_LISTEN` a read-only
//! listener, and runs the hub's upkeep, writing backups into `hub/backups`. A daemon serves the
//! hub itself only on a machine whose hub has no service yet (see
//! [`loops::daemon_serves_hub`]).

pub(crate) mod assemble;
mod cli;
pub(crate) mod cloud;
mod cloud_turn;
pub use cloud::{CloudDaemon, cloud_options};
mod db_upkeep;
mod desk;
pub mod drill;
mod git_upkeep;
mod loops;
#[cfg(test)]
pub(crate) use loops::main_round;
pub(crate) mod machine_state;
mod restart_window;
mod selfupdate;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ignite_core::config::Config;
use ignite_core::ids::Commit;
use ignite_core::manifest::Manifest;
use ignite_core::time::SystemClock;
use ignite_core::traits::{Clock, Error, Result};

/// The activity name used while the daemon is starting up.
pub(crate) const STARTUP_ACTIVITY: &str = "ignite-startup";

/// Records the current startup step on the active startup activity (shown by `ignite status`
/// while the daemon starts) and writes it to the Windows daemon log so a stall before `started`
/// leaves the last step on disk. Does nothing outside daemon startup (such as in a verb process
/// that reuses [`assemble::Base::read`]).
pub(crate) fn startup_step(home: &Path, text: &str) {
    let Some(activity) = crate::steps::current() else {
        return;
    };
    if *activity.kind() != crate::steps::Kind::Loop(STARTUP_ACTIVITY.to_owned()) {
        return;
    }
    activity.set_step(text);
    crate::daemon_log::record(
        home,
        SystemClock.now(),
        "daemon",
        format_args!("starting: {text}"),
    );
}

use crate::doctor::NativeHost;
use crate::loop_health::LoopHealth;
use crate::server::{Context, Server};
use crate::update::{ExecRestart, Home, ReleaseBuilder, Startup, TreeBuilder};

/// What one daemon is started with.
#[derive(Clone, Debug)]
pub struct DaemonOptions {
    /// The repository's main checkout.
    pub repo: PathBuf,
    /// The machine's Ignite folder: its identity, local database, runs and records.
    pub home: Home,
    /// The machine's name, which names its table in `ignite.toml`.
    pub hostname: String,
    /// The `ignite` executable that supervisors and the compiler wrapper scripts run.
    pub ignite: PathBuf,
    /// The Ignite commit this daemon runs, which records name.
    pub version: String,
    /// The longest wait of one long poll of the hub's feed, in seconds.
    pub feed_wait_s: u32,
}

/// One assembled daemon.
pub struct Daemon {
    pub server: Arc<Server>,
    pub ctx: Context,
    pub options: DaemonOptions,
    parts: loops::Parts,
}

/// When [`Daemon::start_with`] creates the trees that are missing and resets the ones a stopped
/// daemon left in the middle of something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeSetup {
    /// Before it returns, so every tree is ready when the daemon is.
    Now,
    /// On a thread of its own, after marking them `resetting` (see `crate::trees`), so a
    /// restarted daemon answers without waiting for `git`.
    Background,
}

impl Daemon {
    /// Builds every part, registers the machine with the hub if it has no token yet and creates
    /// the build trees. The background loops start with [`Daemon::run_loops`], and serving is
    /// left to the caller.
    pub fn start(options: DaemonOptions) -> Result<Daemon> {
        Daemon::start_with(options, TreeSetup::Now)
    }

    /// [`Daemon::start`], with the trees set up as `setup` says.
    pub fn start_with(options: DaemonOptions, setup: TreeSetup) -> Result<Daemon> {
        let base = assemble::Base::read(options)?;
        let home_root = &base.options.home.root;
        db_upkeep::compact_at_startup(&base)?;
        let machinery = assemble::machinery(&base, setup)?;
        startup_step(home_root, "setting up check runner, landing and idle work");
        let (checks, landing, idle) = assemble::checking(
            &base,
            &machinery.trees,
            Arc::new(crate::land::express::SchedulerLender(
                machinery.scheduler.clone(),
            )),
        )?;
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
            launcher: machinery.launcher.clone(),
            builds: machinery.builds.clone(),
            session: None,
            tree: None,
        };
        startup_step(home_root, "loading claims and headless dispatch");
        let desks = assemble::desks(&base, &ctx, &machinery)?;
        startup_step(home_root, "recovering CLI worker turns");
        let cli = cli::cli_mode(&base, &ctx, &machinery, &desks)?;
        let awake = Arc::new(ignite_os::system::AwakeClock);
        let health = LoopHealth::with_awake_clock(base.clock.clone(), awake)
            .with_daemon_log(home_root.clone());
        let parts = loops::Parts {
            ctx: ctx.clone(),
            client: base.client.clone(),
            trees: machinery.trees.clone(),
            manifests: Arc::new(crate::manifests::Reload {
                repo: base.options.repo.clone(),
                config: base.config.clone(),
                manifest: base.live.clone(),
                trees: machinery.trees.clone(),
            }),
            checks,
            landing,
            idle,
            claims: desks.claims.clone(),
            headless_dispatch: desks.headless_dispatch.clone(),
            scheduler: machinery.scheduler.clone(),
            facts: base.facts.clone(),
            sender_db: Mutex::new(Some(base.open()?)),
            home: base.options.home.clone(),
            version: base.options.version.clone(),
            hostname: base.options.hostname.clone(),
            feed_wait_s: base.options.feed_wait_s,
            update: Arc::new(self_update(&base, &machinery.scheduler, &machinery.trees)),
            health: health.clone(),
            reporter: Arc::new(crate::justiciar::Reporter::new(
                base.options.home.root.clone(),
                crate::doctor::Host::hostname(&crate::doctor::NativeHost),
                base.options.version.clone(),
                health,
                desks.headless_dispatch.clone(),
            )),
            emergencies: Arc::new(crate::emergency::Emergencies::new(
                base.clock.clone(),
                Some(base.open()?),
            )),
            rushes: Arc::new(crate::rush::Rushes {
                db: Mutex::new(base.open()?),
                clock: base.clock.clone(),
            }),
            cli,
            titles: Arc::new(crate::session_title::TitleHook::new(
                crate::session_title::app_data(&|name: &str| std::env::var(name).ok()),
            )),
        };
        startup_step(home_root, "opening handles and resuming orphan verbs");
        let server = assemble::server(&base, &ctx, &parts, &desks)?;
        // The server has run again, or ended, every handle the previous daemon left running, so
        // a command left for a handle that no longer runs has nobody to collect it.
        crate::adopt::sweep_orphans(machinery.adopting.clone(), server.handles().clone());
        let _ = parts.update.drain.set(server.clone());
        server.register_late(Box::new(drill::RestartVerb {
            update: parts.update.clone(),
            server: Arc::downgrade(&server),
            executable: base.options.ignite.clone(),
            database: base.options.home.root.join("daemon.db"),
        }));
        Ok(Daemon {
            server,
            ctx,
            options: base.options,
            parts,
        })
    }

    /// Starts the background loops: the outbox and heartbeat, tip verification, idle work,
    /// the stall check, the main checkout's fast-forward and fleet metrics.
    pub fn run_loops(&self) {
        self.parts.spawn(&self.server);
    }

    /// What each background loop has done lately, which `status` and `doctor` show.
    pub fn loop_health(&self) -> LoopHealth {
        self.parts.health.clone()
    }

    /// Verifies the integration branch's newest commit once, now, as one round of the tip loop
    /// would.
    pub fn verify_tip(&self) -> Result<crate::tip::TipOutcome> {
        self.parts.verify_tip()
    }

    /// Serves the socket until the process ends.
    pub fn serve(&self, socket: &Path) -> std::io::Result<()> {
        crate::server::serve(&self.server, &socket.to_string_lossy())
    }
}

/// Updates this daemon to new releases: builds them in `update/update-tree` in the home
/// folder, apart from the build trees, and restarts with [`ExecRestart`]. The build and its
/// selftest run on the machine's express cores, borrowing free cores from `scheduler` (see
/// [`crate::update::direct`]).
fn self_update(
    base: &assemble::Base,
    scheduler: &Arc<crate::sched::Scheduler>,
    trees: &crate::trees::Trees,
) -> selfupdate::SelfUpdate {
    let options = &base.options;
    let update = options.home.update_dir();
    let express = |log: &str| -> Arc<dyn ignite_core::traits::Launcher> {
        Arc::new(crate::update::direct::ExpressLauncher {
            cores: base.derived.express_cores,
            lender: Some(Arc::new(crate::land::express::SchedulerLender(
                scheduler.clone(),
            ))),
            log: update.join(log),
        })
    };
    selfupdate::SelfUpdate {
        own: Commit::new(&options.version).ok(),
        git: base.git.clone(),
        builder: Arc::new(ReleaseBuilder {
            tree: TreeBuilder {
                repo: options.repo.clone(),
                work: options.home.update_dir(),
            },
            launcher: express("build.log"),
            retry_launcher: cfg!(windows).then(|| express("build.retry.log")),
        }),
        store: options.home.store(),
        master: base.config.repository.release_branch().to_owned(),
        promotion_branch: base.config.repository.master.clone(),
        checks: crate::update::scope::checks_dir(&base.config),
        restart: Box::new(ExecRestart),
        ready: Mutex::new(None),
        rounds: std::sync::atomic::AtomicU32::new(0),
        ahead_of: Mutex::default(),
        candidate_seen: Mutex::default(),
        building: Mutex::default(),
        failed: Mutex::default(),
        selftest: Arc::new(crate::update::selftest::SupervisedSelftest {
            launcher: express("selftest.log"),
            repo: options.repo.clone(),
        }),
        hub: base.hub.clone(),
        clock: base.clock.clone(),
        machine: base.machine.clone(),
        host: options.hostname.clone(),
        hub_service: Arc::new(NativeHubService {
            dir: options.home.root.join("hub"),
        }),
        hub_kicked: Mutex::default(),
        drain: std::sync::OnceLock::new(),
        adopted: Mutex::default(),
        release_seen: Mutex::default(),
        window: Mutex::new(restart_window::RestartWindow::new(base.config.self_update)),
        checkout: Arc::new(selfupdate::RepositoryCheckout {
            trees: trees.clone(),
            repo: options.repo.clone(),
        }),
    }
}

/// This machine's hub login service, through `ignite_os::service`, whose hub keeps its database
/// in `dir` (see [`run_hub`]).
struct NativeHubService {
    dir: std::path::PathBuf,
}

impl selfupdate::HubService for NativeHubService {
    fn installed(&self) -> bool {
        use ignite_os::service::Service;
        ignite_os::Native.hub_installed().unwrap_or(false)
    }

    fn kickstart(&self) -> std::io::Result<()> {
        use ignite_os::service::Service;
        ignite_os::Native.kickstart_hub()
    }

    fn adopt(&self, version: &Commit) -> std::io::Result<()> {
        ignite_hub::upkeep::adopt_version::ask(&self.dir, version)
    }
}

/// How long `ignite hub` tries again to listen on an address that is taken: its login service
/// may start it again before the old hub process has let go of the port.
const HUB_BIND_WINDOW: std::time::Duration = std::time::Duration::from_secs(10);

/// Raises the soft open-file limit before anything opens a file. A login service inherits
/// launchd's limit of 256 descriptors, which a burst of builds passes, so builds failed with
/// "Too many open files". The commands the process starts inherit the raised limit.
fn raise_open_file_limit() {
    if let Err(error) = ignite_os::files::raise_open_file_limit(ignite_os::files::WANTED_OPEN_FILES)
    {
        eprintln!("ignite: cannot raise the open-file limit: {error}");
    }
}

/// Raises the process scheduling priority to normal when started below normal (for example by a
/// Windows scheduled task without `<Priority>4</Priority>`), so child build processes are not
/// starved onto efficiency cores.
fn raise_process_priority() {
    if let Err(error) = ignite_os::proc::raise_normal_priority() {
        eprintln!("ignite: cannot raise the process priority: {error}");
    }
}

/// The hidden `ignite hub` subcommand, which the hub's login service runs from `bin/current`:
/// serves the hub at the addresses in `IGNITE_HUB_LISTEN` and `IGNITE_HUB_PUBLIC_LISTEN`, and
/// runs its upkeep, until the process ends. It does nothing else, so it starts in well under a
/// second, and a daemon restart or crash on this machine leaves it serving. The hub reports
/// this executable's commit as its version in heartbeat replies, which every daemon follows.
/// Returns the exit code.
pub fn run_hub(cwd: &Path) -> i32 {
    raise_open_file_limit();
    let home = Home::from_env();
    let Some(addresses) = loops::HubAddresses::from_env() else {
        eprintln!(
            "ignite: IGNITE_HUB_LISTEN is not set, so there is no address to serve the hub at"
        );
        return 1;
    };
    let repo = checkout(cwd, &home);
    let version = running_version();
    crate::crash::install_hook(home.root.clone(), version.clone());
    // A daemon asked to stop (`launchctl kickstart -k`, `bootout`, an install) records a clean
    // stop before it ends, so that neither crash-loop guard counts the restart.
    let stop_home = home.clone();
    if let Err(error) = ignite_os::terminate::on_terminate(Box::new(move || {
        crate::update::record_clean_stop(&stop_home, "asked to stop (SIGTERM)");
    })) {
        eprintln!("ignite: a stop will count as a crash: {error}");
    }
    // The daemon's scheduler finds the hub through this lock and PID file, so the hub's CPU
    // counts as Ignite's and not as load from outside it (see `crate::sched::roots`).
    let _hub_lock = match crate::sched::roots::hold_hub(&home.root) {
        Ok(lock) => lock,
        Err(error) => {
            eprintln!("ignite: cannot record the hub's PID: {error}");
            None
        }
    };
    let dir = home.root.join("hub");
    if let Err(error) = loops::serve_hub_at(&repo, &addresses, &dir, &version, HUB_BIND_WINDOW) {
        eprintln!("ignite: the hub did not start: {error}");
        return 1;
    }
    eprintln!(
        "ignite: serving the hub {version} at {}{}{}",
        addresses.listen,
        addresses
            .public
            .as_ref()
            .map_or_else(String::new, |public| format!(", read-only at {public}")),
        addresses
            .cloud
            .as_ref()
            .map_or_else(String::new, |cloud| format!(
                ", for cloud workers at {cloud}"
            ))
    );
    // The listeners and the upkeep run on threads of their own; any of them stopping ends the
    // process (see `crate::crash::spawn_loop`).
    loop {
        std::thread::park();
    }
}

/// This executable, resolved, and the commit it was built from ("unknown" for one that is not
/// in the executable store).
fn running_executable() -> (PathBuf, String) {
    let ignite = std::env::current_exe()
        .and_then(ignite_os::paths::canonicalize)
        .unwrap_or_default();
    let version = crate::update::ExecutableStore::version_of(&ignite)
        .map_or_else(|| "unknown".to_owned(), |commit| commit.to_string());
    (ignite, version)
}

fn running_version() -> String {
    running_executable().1
}

/// The hidden `ignite daemon` subcommand: runs the daemon until the process ends, for the
/// main checkout of the repository at `cwd` or, outside one (the login service starts it in
/// `/`), for the checkout `ignite install` recorded. Returns the exit code.
pub fn run_daemon(cwd: &Path) -> i32 {
    // First of all, while this image has started no child of its own: the children it has were
    // started by the image an `exec` restart replaced, and nothing else would ever reap them.
    crate::update::reap_inherited();
    raise_open_file_limit();
    raise_process_priority();
    let home = Home::from_env();
    // First, before anything this build could fail at: records the start, and goes back to the
    // last-good build if this one crash-loops.
    if let Some(code) = crate::update::guard_start(&home) {
        return code;
    }
    // A rollback drill: a build the fault file names exits as one that crashes at start would.
    if let Some(code) = drill::fault_exit(&home, running_version) {
        return code;
    }
    let repo = checkout(cwd, &home);
    // Held for the life of the process: one daemon per machine.
    let lock = match crate::machine_lock::hold(&home) {
        Ok(lock) => lock,
        Err(error) => {
            crate::update::forget_start(&home);
            crate::daemon_log::report(&home.root, format_args!("{error}"));
            return 1;
        }
    };
    let (ignite, version) = running_executable();
    // A newer release must not delete this one while it runs.
    crate::update::hold_release(&ignite);
    // From here on, a panic anywhere in the daemon leaves a record in the home folder.
    crate::crash::install_hook(home.root.clone(), version.clone());
    // A daemon asked to stop (`launchctl kickstart -k`, `bootout`, an install) records a clean
    // stop before it ends, so that neither crash-loop guard counts the restart.
    let stop_home = home.clone();
    if let Err(error) = ignite_os::terminate::on_terminate(Box::new(move || {
        crate::update::record_clean_stop(&stop_home, "asked to stop (SIGTERM)");
    })) {
        eprintln!("ignite: a stop will count as a crash: {error}");
    }
    let store = home.store();
    let own = Commit::new(&version).ok();
    crate::doctor::remember_running_version(own.clone());
    if let Some(own) = &own
        && let Startup::RollBack { to, reason } = store.startup(own, crate::update::started_at())
    {
        crate::daemon_log::report(&home.root, format_args!("rolling back: {reason}"));
        let error = crate::update::restart_into(&ExecRestart, &store.path(&to));
        crate::daemon_log::report(&home.root, format_args!("{error}"));
        return 1;
    }
    if let Some(own) = own {
        // A release that is still up after a while has come up: its trial ends, and later it
        // becomes the last-good build.
        crate::update::spawn_health_marks(store, own);
    }
    let options = DaemonOptions {
        repo,
        home: home.clone(),
        hostname: crate::doctor::Host::hostname(&NativeHost),
        ignite,
        version,
        feed_wait_s: 60,
    };
    let starting = crate::server::Starting::new();
    let startup = starting.enter();
    startup_step(&home.root, "listening on the daemon socket");
    let accept = match accept_during_start(starting.clone()) {
        Ok(accept) => accept,
        Err(error) => {
            crate::daemon_log::report(&home.root, format_args!("{error}"));
            return 1;
        }
    };
    if loops::HubAddresses::from_env().is_some() {
        startup_step(&home.root, "checking whether to serve the hub");
        let hub_service = {
            use ignite_os::service::Service;
            ignite_os::Native.hub_installed().unwrap_or(false)
        };
        // A hub the daemon cannot serve, such as one whose address the hub's own service already
        // holds, does not stop the daemon: the daemon is every verb on this machine, and the hub
        // has its own service.
        if let Err(error) = loops::serve_hub_if_asked(&options, hub_service) {
            eprintln!("ignite: the daemon does not serve the hub: {error}");
        }
    }
    let started = Daemon::start_with(options, TreeSetup::Background)
        .map_err(|error| format!("the daemon did not start: {error}"));
    let daemon = match started {
        Ok(daemon) => daemon,
        Err(reason) => {
            crate::daemon_log::report(&home.root, format_args!("{reason}"));
            starting.failed(reason);
            // Release the machine lock before waiting for clients to read the failure, so a
            // concurrent start waiting on the lock can take over instead of exiting too.
            drop(lock);
            // Gives the requests that waited for the start a moment to read why it failed.
            std::thread::sleep(std::time::Duration::from_millis(500));
            return 1;
        }
    };
    crate::daemon_log::record(
        &home.root,
        daemon.parts.health.now(),
        "daemon",
        format_args!("started {}", daemon.options.version),
    );
    drop(startup);
    starting.ready(daemon.server.clone());
    let _lock = lock;
    daemon.run_loops();
    match accept.join() {
        Ok(Ok(())) => 0,
        Ok(Err(error)) => {
            crate::daemon_log::report(&home.root, format_args!("cannot serve the socket: {error}"));
            1
        }
        Err(_) => 1,
    }
}

/// Serves the socket during startup so that requests can wait for the daemon to be ready.
fn accept_during_start(
    starting: Arc<crate::server::Starting>,
) -> std::result::Result<std::thread::JoinHandle<std::io::Result<()>>, String> {
    let socket = crate::server::default_socket();
    let listener = listen(&socket)
        .map_err(|error| format!("cannot serve the socket {}: {error}", socket.display()))?;
    std::thread::Builder::new()
        .name("ignite-accept".to_owned())
        .spawn(move || crate::server::serve_starting(&starting, listener.as_ref()))
        .map_err(|error| format!("cannot start the thread that serves the socket: {error}"))
}

/// Listens on the daemon's socket. With the machine's lock held, a listener already on it can
/// only be a daemon that is exiting (on Windows a restart starts the new process before the old
/// one's pipe is gone), so a socket in use is tried again for as long as the lock was waited for.
fn listen(socket: &Path) -> std::io::Result<Box<dyn ignite_os::ipc::Listener>> {
    use ignite_os::ipc::Ipc;
    let name = socket.to_string_lossy();
    let started = std::time::Instant::now();
    loop {
        match ignite_os::Native.listen(&name) {
            Err(error)
                if error.kind() == std::io::ErrorKind::AddrInUse
                    && started.elapsed() < crate::machine_lock::RESTART_WAIT =>
            {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            other => return other,
        }
    }
}

/// The main checkout of the repository at `cwd` if `cwd` holds an `ignite.toml`, else the
/// checkout recorded in the home folder. A daemon started in a linked worktree serves the main
/// checkout, as one started by the login service does.
pub(crate) fn checkout(cwd: &Path, home: &Home) -> PathBuf {
    if cwd.join("ignite.toml").is_file() {
        return crate::update::main_checkout(cwd);
    }
    std::fs::read_to_string(home.checkout_file())
        .map_or_else(|_| cwd.to_path_buf(), |text| PathBuf::from(text.trim()))
}

/// The Rust toolchain every input hash includes: `rustc --version`, run in the checkout so that
/// its toolchain file applies, or empty where `rustc` cannot run.
pub(crate) fn toolchain(repo: &Path) -> String {
    std::process::Command::new("rustc")
        .arg("--version")
        .current_dir(repo)
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_default()
}

pub(crate) fn read_config(repo: &Path) -> Result<Config> {
    let path = repo.join("ignite.toml");
    let text = std::fs::read_to_string(&path)
        .map_err(|e| Error::Invalid(format!("{}: {e}", path.display())))?;
    let (config, unknown) = Config::parse_with_unknown(&path.to_string_lossy(), &text)
        .map_err(|e| Error::Invalid(e.to_string()))?;
    for key in unknown {
        eprintln!(
            "ignite: {}: ignoring the unknown key {key}; a newer Ignite may know it",
            path.display()
        );
    }
    Ok(config)
}

/// Every `*.toml` in the repository's manifest directory, parsed together.
pub(crate) fn read_manifest(repo: &Path, config: &Config) -> std::result::Result<Manifest, String> {
    crate::manifests::read_directory(&repo.join(&config.repository.checks))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daemon_start_io_error_names_the_unusable_trees_path() {
        let base = ignite_core::test_files::temp_dir()
            .join(format!("ignite-start-io-path-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let repo = base.join("repo");
        let checks = repo.join("checks");
        let home = base.join("home");
        std::fs::create_dir_all(&checks).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        // A regular file where the trees root parent should be makes `create_dir_all` fail
        // with an I/O error on every platform.
        let blocker = base.join("not-a-dir");
        std::fs::write(&blocker, "x").unwrap();
        let bad_trees = blocker.join("trees");
        let config = format!(
            "[repository]\n\
             remote = \"origin\"\n\
             master = \"master\"\n\
             staging = \"staging\"\n\
             trees = \"{}\"\n\
             checks = \"checks\"\n\
             [hub]\n\
             url = \"http://127.0.0.1:1\"\n\
             project = \"test\"\n\
             [gate]\n\
             threshold = 0.01\n",
            bad_trees.display().to_string().replace('\\', "/")
        );
        std::fs::write(repo.join("ignite.toml"), config).unwrap();
        std::fs::write(
            home.join("machine.json"),
            r#"{"machine":"m-12345678","token":"tok"}"#,
        )
        .unwrap();

        let error = Daemon::start_with(
            DaemonOptions {
                repo,
                home: Home { root: home },
                hostname: "alpha".to_owned(),
                ignite: PathBuf::from("ignite"),
                version: "unknown".to_owned(),
                feed_wait_s: 1,
            },
            TreeSetup::Background,
        )
        .err()
        .expect("start_with should fail on an unusable trees path");
        let message = error.to_string();
        assert!(
            message.contains("not-a-dir") && message.contains("trees"),
            "error should name the failing trees path: {message}"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn startup_step_records_on_the_startup_activity_only() {
        let home = ignite_core::test_files::temp_dir()
            .join(format!("ignite-startup-step-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();

        // Outside daemon startup, `startup_step` is a no-op and writes no log.
        startup_step(&home, "ignored outside startup");
        assert!(!home.join("ignite.daemon.log").exists());

        let starting = crate::server::Starting::new();
        let _entered = starting.enter();
        startup_step(&home, "marking unfinished trees");
        if cfg!(windows) {
            let log = std::fs::read_to_string(home.join("ignite.daemon.log")).unwrap();
            assert!(log.contains("starting: marking unfinished trees"), "{log}");
        }
        let _ = std::fs::remove_dir_all(&home);
    }
}
