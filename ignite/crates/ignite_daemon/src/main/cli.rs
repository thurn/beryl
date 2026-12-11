//! Connects the CLI worker supervisors to the daemon’s launch, health and ticket loops.

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use ignite_core::cli::CliApp;
use ignite_core::traits::Result;

use super::assemble::{Base, Desks, Machinery};
use super::loops::Parts;
use crate::clid::health::{Health, HealthEffects};
use crate::clid::start::TurnLauncher;
use crate::clid::{self, CliDaemon, CliSetup, SupervisedTurns};
use crate::cloud_launch::{
    self, CloudLauncher, CodexCloud, LauncherParts, ProgramCli, ProgramCodex,
};
use crate::dispatchd::HeadlessDispatch;
use crate::doctor::{Host as _, NativeHost};
use crate::pool::Pool;
use crate::server::Context;

/// How long the `ignite-cli` loop may go without finishing a round before `ignite doctor` calls
/// it stuck. A round reads each running turn's log and may release a ticket through the hub.
const CLI_STALLS_AFTER: Duration = Duration::from_mins(10);
/// How often the health loop looks for a probe that is due.
const HEALTH_EVERY: Duration = Duration::from_secs(30);
/// A round of the health loop runs one probe turn per app, each of which its supervisor ends
/// after `clid::health::PROBE_HANG_S`.
const HEALTH_STALLS_AFTER: Duration = Duration::from_mins(30);
/// The name the health loop registers under.
const HEALTH_LOOP: &str = "ignite-cli-health";
/// How often the daemon asks for tickets. A step asks the hub for tickets only
/// while a ticket tree is free.
const DISPATCH_EVERY: Duration = Duration::from_secs(10);
/// A dispatch round asks for a batch of workers and reads each reserved ticket.
const DISPATCH_STALLS_AFTER: Duration = Duration::from_mins(10);
/// The name the dispatch loop registers under.
const DISPATCH_LOOP: &str = "ignite-cli-dispatch";
/// How often the cloud launcher follows its sessions and asks for cloud work.
const CLOUD_EVERY: Duration = Duration::from_secs(15);
/// A round of the cloud launcher runs at most two short turns, each with a hang limit of five
/// minutes, and sends a few messages.
const CLOUD_STALLS_AFTER: Duration = Duration::from_mins(20);
/// The Ignite session a cloud launch turn's cost is recorded under.
const CLOUD_LAUNCH_SESSION: &str = "cloud-launcher";

/// The CLI pool and what its loops need.
pub struct CliMode {
    daemon: Arc<CliDaemon>,
    health: Arc<Health>,
    providers: Vec<(String, Arc<dyn CliApp>)>,
    headless_dispatch: Arc<HeadlessDispatch>,
    ctx: Context,
    /// The cloud launcher, on the machine `[pool.cloud] launcher` names.
    cloud: Option<Arc<CloudLauncher>>,
}

/// Builds the CLI pool when `ignite.toml` gives any app a CLI program, starts the turns a
/// stopped daemon recorded and never started, and connects the pool to headless dispatch.
/// Returns `None` when no app has a program.
pub fn cli_mode(
    base: &Base,
    ctx: &Context,
    machinery: &Machinery,
    desks: &Desks,
) -> Result<Option<Arc<CliMode>>> {
    let checkout = base.options.repo.clone();
    let mut setup = CliSetup::from_config(checkout.clone(), &base.config);
    let missing = setup.retain_installed(|program| NativeHost.tool_path(program).is_some());
    for app in &missing {
        eprintln!("ignite: {app} is not in CLI mode here: its program is not on the PATH");
    }
    if setup.apps.is_empty() {
        return Ok(None);
    }
    let providers = setup
        .apps
        .iter()
        .map(|(name, setup)| (name.clone(), setup.app.clone()))
        .collect();
    let home = base.options.home.root.clone();
    let pool = Arc::new(Pool::new(base.open()?));
    let cloud = cloud_launcher(base, ctx, machinery, pool.clone()).map(Arc::new);
    // Turns start without the scheduler: the CLI program itself uses little CPU, and the
    // builds and checks it asks for take their cores through Ignite's verbs.
    let turns = Arc::new(SupervisedTurns::new(
        TurnLauncher::new(
            machinery.supervised.clone(),
            &base.options.ignite,
            home.clone(),
            checkout.clone(),
        ),
        home.clone(),
    ));
    // A probe turn is one short model turn that uses almost no CPU, so it starts without the
    // scheduler too: on a machine whose cores builds hold, it used to wait minutes for a core
    // while the app's slots stayed withheld.
    let health = Arc::new(
        Health::new(pool.clone(), home, base.options.hostname.clone()).with_probe_launcher(
            Arc::new(crate::supervise::Unscheduled(machinery.supervised.clone())),
        ),
    );
    let daemon = Arc::new(
        CliDaemon::new(setup, pool, desks.host.clone(), base.clock.clone(), turns)
            .with_effects(Arc::new(HealthEffects {
                health: health.clone(),
                ctx: ctx.clone(),
            }))
            .with_machine(base.machine.clone()),
    );
    match daemon.recover() {
        Ok(0) => {}
        Ok(started) => eprintln!("ignite: started {started} CLI turns a stopped daemon recorded"),
        Err(error) => eprintln!("ignite: CLI turns not recovered at start: {error}"),
    }
    desks
        .headless_dispatch
        .set_cli(daemon.clone(), &base.config);
    Ok(Some(Arc::new(CliMode {
        daemon,
        health,
        providers,
        headless_dispatch: desks.headless_dispatch.clone(),
        ctx: ctx.clone(),
        cloud,
    })))
}

/// The cloud launcher when this machine is `[pool.cloud] launcher`. Its launch turns run under
/// the supervisor without the scheduler, as worker turns do, and their cost goes to the hub's
/// metrics as a worker turn's does.
fn cloud_launcher(
    base: &Base,
    ctx: &Context,
    machinery: &Machinery,
    pool: Arc<Pool>,
) -> Option<CloudLauncher> {
    let costs_ctx = ctx.clone();
    let session = ignite_core::ids::SessionId::new(CLOUD_LAUNCH_SESSION).ok()?;
    let costs = move |ticket: &ignite_core::ids::TicketId,
                      events: &ignite_core::cli::TurnEvents| {
        let recorded = clid::health::record_turn(
            &pool,
            &costs_ctx,
            "claude",
            &session,
            Some(ticket),
            1,
            events,
        );
        if let Err(error) = recorded {
            eprintln!("ignite: the cost of a cloud launch turn was not queued: {error}");
        }
    };
    CloudLauncher::new(
        &base.config,
        &base.options.hostname,
        LauncherParts {
            machine: base.machine.clone(),
            os: base.os,
            hub: base.client.clone(),
            cli: Arc::new(ProgramCli {
                launcher: machinery.supervised.clone(),
                cwd: base.options.repo.clone(),
            }),
            codex: base
                .config
                .pool
                .cloud
                .as_ref()
                .and_then(|cloud| cloud.codex.as_ref())
                .map(|driver| {
                    Arc::new(ProgramCodex {
                        command: vec![driver.program.clone()],
                        cwd: base.options.repo.clone(),
                    }) as Arc<dyn CodexCloud>
                }),
            clock: base.clock.clone(),
            costs: Box::new(costs),
            home: base.options.home.root.clone(),
        },
    )
}

impl CliMode {
    /// Starts the `ignite-cli`, `ignite-cli-health` and `ignite-cli-dispatch` loops.
    pub fn spawn(&self, parts: &Parts) {
        let daemon = self.daemon.clone();
        parts.start_loop(clid::LOOP, CLI_STALLS_AFTER, move |ticker| {
            loop {
                ticker.round(|| {
                    daemon.step().map_err(|error| {
                        eprintln!("ignite: CLI turns: {error}");
                        format!("CLI turns: {error}")
                    })
                });
                thread::sleep(Duration::from_secs_f64(clid::STEP_S));
            }
        });
        let (health, apps, ctx) = (
            self.health.clone(),
            self.providers.clone(),
            self.ctx.clone(),
        );
        parts.start_loop(HEALTH_LOOP, HEALTH_STALLS_AFTER, move |ticker| {
            loop {
                ticker.round(|| {
                    let running: Vec<_> = apps
                        .iter()
                        .map(|(name, app)| (name.as_str(), app.as_ref()))
                        .collect();
                    health.tick(&ctx, &running);
                    Ok(())
                });
                thread::sleep(HEALTH_EVERY);
            }
        });
        if let Some(launcher) = self.cloud.clone() {
            parts.start_loop(cloud_launch::LOOP, CLOUD_STALLS_AFTER, move |ticker| {
                loop {
                    ticker.round(|| match launcher.round() {
                        Ok(_) => Ok(()),
                        Err(error) => {
                            eprintln!("ignite: cloud launcher: {error}");
                            Err(format!("cloud launcher: {error}"))
                        }
                    });
                    thread::sleep(CLOUD_EVERY);
                }
            });
        }
        let (headless_dispatch, ctx) = (self.headless_dispatch.clone(), self.ctx.clone());
        parts.start_loop(DISPATCH_LOOP, DISPATCH_STALLS_AFTER, move |ticker| {
            loop {
                ticker.round(|| {
                    if headless_dispatch.cli_apps().next().is_some() {
                        headless_dispatch.tick(&ctx);
                    }
                    Ok(())
                });
                thread::sleep(DISPATCH_EVERY);
            }
        });
    }
}
