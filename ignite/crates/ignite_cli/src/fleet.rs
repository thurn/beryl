//! Operator commands for the fleet settings. They talk to the hub directly.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

use clap::{Subcommand, ValueEnum};
use serde_json::{Value, json};

use ignite_core::fleet::{
    CloudPolicy, FleetSettings, FleetUpdate, FleetView, MachineState, ProviderSample,
    SESSION_STATE_HOURS, TreeSpace, summary,
};
use ignite_core::machine_speed::Speed;
use ignite_core::protocol::client::{Exit, Reply};
use ignite_core::protocol::cloud::{
    CloudManualLaunched, CloudProvider, CloudStatus, MANUAL_LAUNCH_ROUTE, MISROUTE_DAYS,
    format_holding_sessions, session_url,
};
use ignite_core::shares::{DEFAULT_GENERAL_ALLOCATION, Source};
use ignite_core::time::Timestamp;

use crate::client::session_from_env;
use crate::ticket::http::{Failure, Hub, Result, usage};

#[derive(Debug, Subcommand)]
pub enum FleetCommand {
    /// Change a machine's state and build tree settings.
    Machine {
        name: String,
        #[arg(long, value_enum)]
        state: Option<State>,
        /// Return the machine to active after this many hours. A session that sets
        /// checks-only or off gets 4 hours unless it passes --indefinitely.
        #[arg(
            long,
            value_name = "HOURS",
            requires = "state",
            conflicts_with = "indefinitely"
        )]
        for_hours: Option<f64>,
        /// Keep a checks-only or off state until someone changes it.
        #[arg(long, requires = "state")]
        indefinitely: bool,
        /// Absolute tree directory, or "default" to use the repository setting.
        #[arg(long)]
        trees_root: Option<String>,
        /// Space in decimal gigabytes, or "auto" on a dedicated volume.
        #[arg(long, value_name = "GB|auto")]
        tree_space_gb: Option<TreeSpace>,
        /// Maximum size of one tree's build directories in decimal gigabytes.
        #[arg(long)]
        tree_ceiling_gb: Option<u32>,
        /// The machine's speed relative to the fastest (1.0), replacing the hub's measurement,
        /// or "measured" to use the measurement again. Work that holds master back goes to the
        /// fastest machine that can take it.
        #[arg(long, value_name = "N|measured", value_parser = parse_speed)]
        speed: Option<SpeedSetting>,
    },
    /// Change a provider's settings.
    Provider {
        name: String,
        #[arg(long, conflicts_with = "off")]
        on: bool,
        #[arg(long)]
        off: bool,
        /// Relative weight, from 0 to 1000. Zero turns the provider off.
        #[arg(long)]
        share: Option<u32>,
        /// Hold at this percentage of a weekly plan window, from 1 to 100.
        #[arg(long)]
        stop_percent: Option<u32>,
        /// Hold at this percentage of the 5-hour plan window, from 1 to 100.
        #[arg(long)]
        five_hour_stop_percent: Option<u32>,
        /// Continue past the usage threshold and let the provider enforce its limits.
        #[arg(long, action = clap::ArgAction::Set)]
        ignore_usage_threshold: Option<bool>,
        /// Take work only when no other provider can take the ticket, such as when every plan
        /// provider is on a usage hold. Use it for a provider billed per token.
        #[arg(long, action = clap::ArgAction::Set)]
        fallback: Option<bool>,
        /// Hold new work once the provider's CLI turns have cost this many dollars in the
        /// current UTC month. Zero removes the budget. Use it for a provider billed per token.
        #[arg(long)]
        monthly_dollars: Option<u32>,
    },
    /// Show or set the General pool's weight, the share of workers for tickets under no epic
    /// relative to the epics' weights.
    Pool {
        /// Relative weight, from 0 to 100,000. Zero parks the General pool.
        #[arg(long)]
        general: Option<u32>,
        /// A source's allocation as `<key>=<weight>`, from 0 to 100,000, or `<key>=default` to
        /// remove it so that the source shares the General pool. Keys: flaky, exploration,
        /// improvement, `bug_reports`, upkeep. Repeatable.
        #[arg(long, value_name = "KEY=WEIGHT|default")]
        source: Vec<String>,
    },
    /// Turn cloud sessions on or off, change how many may be open at once, or launch one
    /// named ticket in the cloud.
    #[command(args_conflicts_with_subcommands = true)]
    Cloud {
        #[command(subcommand)]
        command: Option<CloudCommand>,
        #[arg(long, conflicts_with = "off")]
        on: bool,
        #[arg(long)]
        off: bool,
        /// The most Claude cloud sessions open at once. Zero starts none while the cloud is on.
        #[arg(long)]
        max_sessions: Option<u32>,
        /// The most Codex Cloud sessions dispatch keeps open. Independent of --on/--off and
        /// --max-sessions, but automatic dispatch also needs the codex provider switched on with
        /// a positive share (or a `provider:codex` ticket) and no usage hold.
        #[arg(long)]
        codex_sessions: Option<u32>,
    },
    /// Show, enable or disable the automatic landings freeze, which upkeep declares when `master`
    /// lags. Only a person's session may change it. `ignite emergency` shows a freeze in force.
    Freeze {
        #[arg(long, conflicts_with = "off")]
        on: bool,
        #[arg(long)]
        off: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum CloudCommand {
    /// Start a cloud session for one ticket whether the cloud is on or off, as a trial before
    /// turning it on. The ticket must be one dispatch could send to the cloud. For the operator,
    /// incident commanders, justiciars, graph-repair workers and vizier rounds.
    Launch {
        ticket: String,
        /// The service to start the session in. Codex starts a native Codex Cloud thread in the
        /// saved environment `[pool.cloud.codex]` names, and needs that table.
        #[arg(long, value_enum, default_value_t = Provider::Claude)]
        provider: Provider,
    },
}

/// A `--provider` value of `ignite fleet cloud launch`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Provider {
    Claude,
    Codex,
}

impl From<Provider> for CloudProvider {
    fn from(provider: Provider) -> Self {
        match provider {
            Provider::Claude => Self::Claude,
            Provider::Codex => Self::Codex,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum State {
    Active,
    ChecksOnly,
    Off,
}

impl From<State> for MachineState {
    fn from(state: State) -> Self {
        match state {
            State::Active => Self::Active,
            State::ChecksOnly => Self::ChecksOnly,
            State::Off => Self::Off,
        }
    }
}

/// A `--speed` value: the operator's speed, or `None` to use the measurement.
#[derive(Clone, Copy, Debug)]
pub struct SpeedSetting(Option<Speed>);

fn parse_speed(text: &str) -> std::result::Result<SpeedSetting, String> {
    if text == "measured" {
        return Ok(SpeedSetting(None));
    }
    text.parse().map(|speed| SpeedSetting(Some(speed)))
}

/// When the edit is made and whether a session (rather than the operator) makes it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Editor {
    pub now: Timestamp,
    pub session: bool,
}

impl FleetCommand {
    fn apply(&self, settings: &mut FleetSettings, editor: Editor) {
        match self {
            Self::Machine {
                name,
                state,
                for_hours,
                indefinitely,
                trees_root,
                tree_space_gb,
                tree_ceiling_gb,
                speed,
            } => {
                let mut machine = settings.machine(name);
                if let Some(state) = state {
                    machine.state = (*state).into();
                    let hours = for_hours.or_else(|| {
                        (editor.session && !*indefinitely).then_some(SESSION_STATE_HOURS)
                    });
                    machine.state_until = hours
                        .filter(|_| machine.state != MachineState::Active)
                        .map(|hours| editor.now.plus_seconds(hours * 3600.0));
                }
                if let Some(root) = trees_root {
                    machine.trees.trees_root = (root != "default").then(|| root.clone());
                }
                if let Some(space) = tree_space_gb {
                    machine.trees.tree_space_gb = Some(*space);
                }
                if let Some(ceiling) = tree_ceiling_gb {
                    machine.trees.tree_ceiling_gb = *ceiling;
                }
                if let Some(SpeedSetting(speed)) = speed {
                    machine.speed = *speed;
                }
                settings.machines.insert(name.clone(), machine);
            }
            Self::Provider {
                name,
                on,
                off,
                share,
                stop_percent,
                five_hour_stop_percent,
                ignore_usage_threshold,
                fallback,
                monthly_dollars,
            } => {
                let edit = ProviderEdit {
                    on: *on,
                    off: *off,
                    share: *share,
                    stop_percent: *stop_percent,
                    five_hour_stop_percent: *five_hour_stop_percent,
                    ignore_usage_threshold: *ignore_usage_threshold,
                    fallback: *fallback,
                    monthly_dollars: *monthly_dollars,
                };
                edit.apply(settings, name);
            }
            Self::Pool { general, source } => apply_pool(settings, *general, source),
            Self::Cloud {
                on,
                off,
                max_sessions,
                codex_sessions,
                ..
            } => {
                if !*on && !*off && max_sessions.is_none() && codex_sessions.is_none() {
                    return;
                }
                let mut cloud = settings.cloud();
                if *on || *off {
                    cloud.enabled = *on;
                }
                if let Some(max) = max_sessions {
                    cloud.max_sessions = *max;
                }
                if let Some(codex) = codex_sessions {
                    cloud.codex_sessions = *codex;
                }
                settings.cloud = Some(cloud);
            }
            Self::Freeze { on, off } => {
                if *on || *off {
                    settings.freeze_landings = Some(*on);
                }
            }
        }
    }
}

pub fn run(command: Option<&FleetCommand>, cwd: &Path) -> Reply {
    let env = |name: &str| std::env::var(name).ok();
    let session = session_from_env(env);
    let editor = Editor {
        now: ignite_core::traits::Clock::now(&ignite_core::time::SystemClock),
        session: session.is_some(),
    };
    let actor = session.map_or_else(|| "ignite".to_owned(), |id| id.to_string());
    Hub::load(cwd, actor, env)
        .and_then(|hub| execute(&hub, command, editor))
        .unwrap_or_else(Failure::into_reply)
}

pub(crate) fn execute(hub: &Hub, command: Option<&FleetCommand>, editor: Editor) -> Result<Reply> {
    if let Some(FleetCommand::Cloud {
        command: Some(CloudCommand::Launch { ticket, provider }),
        ..
    }) = command
    {
        return launch(hub, ticket, (*provider).into());
    }
    if let Some(FleetCommand::Pool { source, .. }) = command {
        for text in source {
            parse_source(text).map_err(usage)?;
        }
    }
    let view: FleetView = serde_json::from_str(&hub.get(&["fleet"], &[])?.body).map_err(usage)?;
    let Some(command) = command else {
        return Ok(reply(render(&view), json!(view)));
    };
    if let FleetCommand::Pool {
        general: None,
        source,
    } = command
        && source.is_empty()
    {
        let line = pool_line(&view.settings);
        return Ok(reply(line, pool_json(&view.settings)));
    }
    if let FleetCommand::Freeze {
        on: false,
        off: false,
    } = command
    {
        let enabled = view.settings.freeze_landings();
        let line = view.settings.freeze_line().to_owned();
        return Ok(reply(line, json!({"freeze_landings": enabled})));
    }
    edit(command, view.settings, editor, |update| {
        serde_json::from_str(&hub.put_versioned(&["fleet"], &json!(update))?.body).map_err(usage)
    })
}

/// `ignite fleet cloud launch <ticket>`: reserves the ticket for the cloud, which the launcher's
/// next round starts a session of `provider` for. A Claude launch sends the request as it was
/// before providers were added, so that an older hub still takes it.
fn launch(hub: &Hub, ticket: &str, provider: CloudProvider) -> Result<Reply> {
    let route: Vec<&str> = MANUAL_LAUNCH_ROUTE
        .trim_start_matches('/')
        .split('/')
        .collect();
    // The hub reads the ticket as it reads any ticket argument, so it is sent as typed.
    let mut body = json!({ "ticket": ticket });
    if !provider.is_claude() {
        body["provider"] = json!(provider);
    }
    let response = hub.post(&route, &body, false)?;
    let launched: CloudManualLaunched = serde_json::from_str(&response.body).map_err(usage)?;
    let on = match launched.provider {
        CloudProvider::Claude => String::new(),
        CloudProvider::Codex => " on codex".to_owned(),
    };
    let text = match &launched.waiting {
        Some(wait) => format!(
            "{} is reserved for the cloud{on} until {}, waiting behind the session cap (position {} in queue; held by {})",
            launched.ticket,
            launched.expires_at,
            wait.position,
            format_holding_sessions(&wait.holding)
        ),
        None => format!(
            "{} is reserved for the cloud{on} until {}; the launcher's next round starts its session",
            launched.ticket, launched.expires_at
        ),
    };
    Ok(reply(text, json!(launched)))
}

fn edit(
    command: &FleetCommand,
    before: FleetSettings,
    editor: Editor,
    put: impl FnMut(&FleetUpdate) -> Result<FleetSettings>,
) -> Result<Reply> {
    edit_with(|settings| command.apply(settings, editor), before, put)
}

/// Writes `apply`'s change to the fleet settings, applying it again once to the hub's newer
/// settings if another edit came first.
pub(crate) fn edit_with(
    apply: impl Fn(&mut FleetSettings),
    mut before: FleetSettings,
    mut put: impl FnMut(&FleetUpdate) -> Result<FleetSettings>,
) -> Result<Reply> {
    let mut attempt = |before: &FleetSettings| {
        let mut settings = before.clone();
        apply(&mut settings);
        settings.validate().map_err(usage)?;
        put(&FleetUpdate {
            version: before.version,
            settings,
        })
    };
    let saved = match attempt(&before) {
        Ok(saved) => saved,
        Err(error) if error.exit == Exit::Conflict => {
            before = error
                .body
                .clone()
                .and_then(|body| serde_json::from_value(body).ok())
                .ok_or(error)?;
            attempt(&before)?
        }
        Err(error) => return Err(error),
    };
    Ok(reply(summary(&before, &saved), json!(saved)))
}

fn reply(text: String, json: Value) -> Reply {
    Reply {
        exit: Exit::Success,
        text,
        json: Some(json),
        handle: None,
    }
}

/// The fields `ignite fleet provider` changes; `None` leaves a field as it is.
struct ProviderEdit {
    on: bool,
    off: bool,
    share: Option<u32>,
    stop_percent: Option<u32>,
    five_hour_stop_percent: Option<u32>,
    ignore_usage_threshold: Option<bool>,
    fallback: Option<bool>,
    monthly_dollars: Option<u32>,
}

impl ProviderEdit {
    fn apply(&self, settings: &mut FleetSettings, name: &str) {
        if !self.on
            && !self.off
            && self.share.is_none()
            && self.stop_percent.is_none()
            && self.five_hour_stop_percent.is_none()
            && self.ignore_usage_threshold.is_none()
            && self.fallback.is_none()
            && self.monthly_dollars.is_none()
        {
            return;
        }
        let mut provider = settings.provider(name);
        if self.on || self.off {
            provider.enabled = self.on;
        }
        provider.share = self.share.unwrap_or(provider.share);
        provider.stop_percent = self.stop_percent.unwrap_or(provider.stop_percent);
        if self.five_hour_stop_percent.is_some() {
            provider.five_hour_stop_percent = self.five_hour_stop_percent;
        }
        provider.ignore_usage_threshold = self
            .ignore_usage_threshold
            .unwrap_or(provider.ignore_usage_threshold);
        provider.fallback = self.fallback.unwrap_or(provider.fallback);
        provider.monthly_dollars = self.monthly_dollars.unwrap_or(provider.monthly_dollars);
        settings.providers.insert(name.to_owned(), provider);
    }
}

/// One usage window's line under its provider, such as
/// `    Monthly budget: ok, 71% used, resets 2027-01-01T00:00:00.000Z, $142.10 of $200 (hub, ...)`.
fn sample_line(sample: &ProviderSample) -> String {
    let label = sample.label.as_deref().unwrap_or("Usage");
    let mut line = format!("    {label}: {}", sample.status);
    if let Some(percent) = sample.percent_used {
        let _ = write!(line, ", {percent}% used");
    }
    if let Some(reset) = &sample.resets_at {
        let _ = write!(line, ", resets {reset}");
    }
    // The monthly window's note says what its percentage is of.
    if let Some(note) = sample
        .note
        .as_ref()
        .filter(|_| ignite_core::plan_usage::is_monthly(label))
    {
        let _ = write!(line, ", {note}");
    }
    let _ = writeln!(line, " ({}, {})", sample.machine, sample.at);
    line
}

fn render(view: &FleetView) -> String {
    let mut text = format!("Fleet settings version {}\n", view.settings.version);
    let machines: BTreeSet<_> = view
        .settings
        .machines
        .keys()
        .chain(view.machines.iter().map(|machine| &machine.name))
        .collect();
    for name in machines {
        let setting = view.settings.machine(name);
        let trees = &setting.trees;
        let root = trees.trees_root.as_deref().unwrap_or("repository default");
        let space = trees
            .tree_space_gb
            .map_or_else(|| "unset".to_owned(), |space| space.to_string());
        let _ = write!(text, "  machine {name}: {}", setting.state);
        if let Some(until) = setting.state_until {
            let _ = write!(text, " until {until}");
        }
        let _ = write!(
            text,
            ", trees root {root}, tree space (GB) {space}, tree ceiling {} GB",
            trees.tree_ceiling_gb,
        );
        for machine in view.machines.iter().filter(|machine| &machine.name == name) {
            let _ = write!(text, " | {}, last seen {}", machine.os, machine.last_seen);
            if let Some(speed) = machine.speed {
                let source = if setting.speed.is_some() {
                    "set"
                } else {
                    "measured"
                };
                let _ = write!(text, ", speed {speed} ({source})");
            }
            if let Some(capacity) = &machine.capacity {
                let _ = write!(
                    text,
                    ", {:.1} free cores, room for {} workers",
                    capacity.free_cores, capacity.worker_room
                );
                if let Some(build_space) = capacity.build_space {
                    let _ = write!(text, ", {build_space}");
                }
            }
        }
        text.push('\n');
    }
    let providers: BTreeSet<_> = view
        .settings
        .providers
        .keys()
        .chain(view.usage.iter().map(|sample| &sample.provider))
        .chain(view.holds.keys())
        .collect();
    for name in providers {
        let setting = view.settings.provider(name);
        let _ = writeln!(
            text,
            "  provider {name}: {}, share {}, {}",
            setting.state(),
            setting.share,
            setting.usage_policy(),
        );
        for sample in view.usage.iter().filter(|sample| &sample.provider == name) {
            text.push_str(&sample_line(sample));
        }
        for hold in view.holds.get(name).into_iter().flatten() {
            let _ = writeln!(text, "    Held: {}", hold.describe());
        }
    }
    let _ = writeln!(text, "{}", pool_line(&view.settings));
    let _ = writeln!(text, "  {}", view.settings.freeze_line());
    if let Some(status) = &view.cloud {
        cloud_lines(&mut text, view.settings.cloud(), status);
    }
    if !view.changes.is_empty() {
        text.push_str("Recent changes\n");
        for change in &view.changes {
            let _ = writeln!(text, "  {} {}: {}", change.at, change.actor, change.summary);
        }
    }
    text
}

/// The General pool's weight, with `(default)` when no weight has been set.
/// Applies `--general` and `--source`. `execute` has already refused a malformed `--source`, so
/// parsing cannot fail here.
fn apply_pool(settings: &mut FleetSettings, general: Option<u32>, source: &[String]) {
    let edits: Vec<_> = source.iter().filter_map(|s| parse_source(s).ok()).collect();
    if general.is_none() && edits.is_empty() {
        return;
    }
    let mut allocations = settings.allocations.take().unwrap_or_default();
    if general.is_some() {
        allocations.general = general;
    }
    for (source, weight) in edits {
        match weight {
            Some(weight) => allocations.sources.insert(source, weight),
            None => allocations.sources.remove(&source),
        };
    }
    settings.allocations = Some(allocations);
}

/// Parses a `--source` value, `<key>=<weight>` or `<key>=default` (`None`). The error lists the
/// valid keys.
fn parse_source(text: &str) -> std::result::Result<(Source, Option<u32>), String> {
    let keys = || Source::ALL.map(Source::key).join(", ");
    let (key, weight) = text.split_once('=').ok_or_else(|| {
        format!(
            "--source {text:?} must be <key>=<weight> or <key>=default; keys: {}",
            keys()
        )
    })?;
    let source = Source::ALL
        .into_iter()
        .find(|source| source.key() == key)
        .ok_or_else(|| format!("unknown source {key:?}; keys: {}", keys()))?;
    if weight == "default" {
        return Ok((source, None));
    }
    let weight = weight.parse().map_err(|_| {
        format!("--source {key}: {weight:?} is not a weight from 0 to 100,000 or \"default\"")
    })?;
    Ok((source, Some(weight)))
}

/// The General pool's weight and every source's allocation, `null` where a source has none.
fn pool_json(settings: &FleetSettings) -> Value {
    let allocations = settings.allocations.clone().unwrap_or_default();
    let sources: serde_json::Map<String, Value> = Source::ALL
        .into_iter()
        .map(|source| {
            (
                source.key().to_owned(),
                json!(allocations.sources.get(&source)),
            )
        })
        .collect();
    json!({ "general": allocations.general, "sources": sources })
}

fn pool_line(settings: &FleetSettings) -> String {
    let allocations = settings.allocations.clone().unwrap_or_default();
    let mut text = match allocations.general {
        Some(weight) => format!("pool         general weight {weight}"),
        None => format!("pool         general weight {DEFAULT_GENERAL_ALLOCATION} (default)"),
    };
    for source in Source::ALL {
        let _ = match allocations.sources.get(&source) {
            Some(weight) => write!(
                text,
                "\n             {} ({}) allocation {weight}",
                source.key(),
                source.label()
            ),
            None => write!(
                text,
                "\n             {} ({}) allocation default (shares the General pool)",
                source.key(),
                source.label()
            ),
        };
    }
    text
}

fn cloud_lines(text: &mut String, policy: CloudPolicy, status: &CloudStatus) {
    let state = if policy.enabled { "on" } else { "off" };
    let open_claude = status
        .sessions
        .iter()
        .filter(|session| session.provider == CloudProvider::Claude)
        .count();
    let open_codex = status
        .sessions
        .iter()
        .filter(|session| session.provider == CloudProvider::Codex)
        .count();
    let _ = writeln!(
        text,
        "  cloud: {state}, {open_claude} of at most {} sessions open; codex: {open_codex} of {} target",
        policy.max_sessions, policy.codex_sessions
    );
    for session in &status.sessions {
        let _ = write!(text, "    {} since {}", session.ticket, session.since);
        match &session.session {
            Some(id) => {
                let _ = write!(text, ", {}", session_url(id));
            }
            None => text.push_str(", reserved"),
        }
        if let Some(at) = session.last_post {
            let _ = write!(text, ", last post {at}");
        }
        text.push('\n');
    }
    for (index, launch) in status.waiting.iter().enumerate() {
        let _ = writeln!(
            text,
            "    waiting #{}: {} ({}) since {}",
            index + 1,
            launch.ticket,
            launch.provider.as_str(),
            launch.since
        );
    }
    for (index, launch) in status.waiting.iter().enumerate() {
        let _ = writeln!(
            text,
            "    waiting #{}: {} ({}) since {}",
            index + 1,
            launch.ticket,
            launch.provider.as_str(),
            launch.since
        );
    }
    if let Some((at, reason)) = &status.refusal {
        let _ = writeln!(text, "    Latest refusal: {reason} ({at})");
    }
    let misroutes = status.misroutes;
    let rate = misroutes.per_hundred().map_or_else(
        || "no claims".to_owned(),
        |rate| format!("{rate:.0} per 100 claims"),
    );
    let _ = writeln!(
        text,
        "    Misroutes over {MISROUTE_DAYS} days: {} of {} claims released with --needs ({rate})",
        misroutes.releases, misroutes.claims
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn operator() -> Editor {
        Editor {
            now: Timestamp::EPOCH,
            session: false,
        }
    }

    fn machine(state: State, for_hours: Option<f64>, indefinitely: bool) -> FleetCommand {
        FleetCommand::Machine {
            name: "cygnus".to_owned(),
            state: Some(state),
            for_hours,
            indefinitely,
            trees_root: None,
            tree_space_gb: None,
            tree_ceiling_gb: None,
            speed: None,
        }
    }

    /// A session's checks-only or off state ends after four hours unless it says otherwise;
    /// the operator's lasts until changed.
    #[test]
    fn a_session_state_gets_an_end_unless_kept_indefinitely() {
        let now = Timestamp::parse("2026-11-26T12:42:00Z").unwrap();
        let until = |command: &FleetCommand, session: bool| {
            let mut settings = FleetSettings::default();
            command.apply(&mut settings, Editor { now, session });
            settings.machine("cygnus").state_until
        };
        let four = Some(now.plus_seconds(4.0 * 3600.0));
        assert_eq!(until(&machine(State::ChecksOnly, None, false), true), four);
        assert_eq!(until(&machine(State::Off, None, true), true), None);
        assert_eq!(until(&machine(State::ChecksOnly, None, false), false), None);
        assert_eq!(
            until(&machine(State::Off, Some(1.0), false), false),
            Some(now.plus_seconds(3600.0))
        );
        assert_eq!(until(&machine(State::Active, Some(1.0), false), true), None);
    }

    /// `ignite fleet cloud --max-sessions 0` changes only the cap, keeps the cloud on, and the
    /// change's summary (which the hub records in the settings history) names the new policy.
    #[test]
    fn fleet_cloud_edits_the_cloud_policy() {
        let before = FleetSettings {
            cloud: Some(CloudPolicy {
                enabled: true,
                max_sessions: 3,
                codex_sessions: 1,
            }),
            ..FleetSettings::default()
        };
        let command = FleetCommand::Cloud {
            command: None,
            on: false,
            off: false,
            max_sessions: Some(0),
            codex_sessions: None,
        };
        let mut sent = Vec::new();
        let result = edit(&command, before.clone(), operator(), |update| {
            sent.push(update.settings.clone());
            Ok(update.settings.clone())
        })
        .unwrap();
        let after = CloudPolicy {
            enabled: true,
            max_sessions: 0,
            codex_sessions: 1,
        };
        assert_eq!(sent[0].cloud, Some(after));
        assert_eq!(
            result.text,
            "cloud: on, at most 0 sessions, Codex keeps 1 open whether the cloud is on or off"
        );
        let mut off = before.clone();
        FleetCommand::Cloud {
            command: None,
            on: false,
            off: true,
            max_sessions: None,
            codex_sessions: None,
        }
        .apply(&mut off, operator());
        assert_eq!(off.cloud().max_sessions, 3);
        assert_eq!(off.cloud().codex_sessions, 1);
        assert!(!off.cloud().enabled);
        let mut codex = before;
        FleetCommand::Cloud {
            command: None,
            on: false,
            off: false,
            max_sessions: None,
            codex_sessions: Some(2),
        }
        .apply(&mut codex, operator());
        assert!(codex.cloud().enabled);
        assert_eq!(codex.cloud().max_sessions, 3);
        assert_eq!(codex.cloud().codex_sessions, 2);
    }

    #[test]
    fn a_conflict_reapplies_only_the_requested_fields_to_the_current_version() {
        let command = FleetCommand::Provider {
            name: "agent".to_owned(),
            on: false,
            off: false,
            share: Some(50),
            stop_percent: None,
            five_hour_stop_percent: None,
            ignore_usage_threshold: None,
            fallback: None,
            monthly_dollars: None,
        };
        let mut current = FleetSettings {
            version: 2,
            ..FleetSettings::default()
        };
        current
            .providers
            .entry("agent".to_owned())
            .or_default()
            .enabled = false;

        let mut calls = Vec::new();
        let result = edit(&command, FleetSettings::default(), operator(), |update| {
            calls.push(update.clone());
            if calls.len() == 1 {
                return Err(Failure {
                    exit: Exit::Conflict,
                    message: "first conflict".to_owned(),
                    body: Some(json!(current)),
                });
            }
            Ok(update.settings.clone())
        })
        .unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].version, 0);
        assert!(calls[0].settings.provider("agent").enabled);
        assert_eq!(calls[1].version, 2);
        assert!(!calls[1].settings.provider("agent").enabled);
        assert_eq!(calls[1].settings.provider("agent").share, 50);
        assert!(result.text.contains("off, share 50"));
    }

    #[test]
    fn pool_general_keeps_sources_and_reapplies_after_a_conflict() {
        let command = FleetCommand::Pool {
            general: Some(400),
            source: Vec::new(),
        };
        let mut sources = std::collections::BTreeMap::new();
        sources.insert(ignite_core::shares::Source::ALL[0], 7);
        let mut current = FleetSettings {
            version: 2,
            ..FleetSettings::default()
        };
        current.allocations = Some(ignite_core::fleet::Allocations {
            general: Some(5),
            sources: sources.clone(),
        });

        let mut calls = Vec::new();
        let result = edit(&command, FleetSettings::default(), operator(), |update| {
            calls.push(update.clone());
            if calls.len() == 1 {
                return Err(Failure {
                    exit: Exit::Conflict,
                    message: "conflict".to_owned(),
                    body: Some(json!(current)),
                });
            }
            Ok(update.settings.clone())
        })
        .unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(
            calls[0].settings.allocations.as_ref().unwrap().general,
            Some(400)
        );
        assert_eq!(calls[1].version, 2);
        let sent = calls[1].settings.allocations.as_ref().unwrap();
        assert_eq!(sent.general, Some(400));
        assert_eq!(sent.sources, sources);
        assert!(result.text.contains("general pool weight 5 -> 400"));
    }
}

#[cfg(test)]
#[path = "fleet_pool_tests.rs"]
mod pool_tests;
