//! `ignite shutdown`: plan a reboot of this machine, so that its work is handed over instead of
//! lost. [`ignite_core::shutdown`] says what happens and when.

use std::path::Path;

use clap::Args;
use serde_json::json;

use ignite_core::fleet::{FleetSettings, FleetView};
use ignite_core::protocol::client::{Exit, Reply};
use ignite_core::shutdown::{Shutdown, parse_duration, parse_moment};
use ignite_core::time::Timestamp;
use ignite_daemon::doctor::{Host as _, NativeHost};

use crate::client::session_from_env;
use crate::ticket::http::{Failure, Hub, Result, usage};

#[derive(Debug, Args)]
pub struct ShutdownArgs {
    /// Shut down after this long, such as 5m, 2h or 1h30m.
    #[arg(long = "in", value_name = "DURATION", conflicts_with_all = ["at", "cancel"])]
    pub after: Option<String>,
    /// Shut down at this local time, such as "7pm", "monday 7pm", "tomorrow 9:30am" or
    /// "2026-12-14 19:00".
    #[arg(long, value_name = "TIME", conflicts_with = "cancel")]
    pub at: Option<String>,
    /// Withdraw the planned shutdown and give the machine back its earlier state.
    #[arg(long)]
    pub cancel: bool,
    /// The machine, by name; this machine when left out.
    #[arg(long)]
    pub machine: Option<String>,
}

pub fn run(args: &ShutdownArgs, cwd: &Path) -> Reply {
    let env = |name: &str| std::env::var(name).ok();
    let session = session_from_env(env);
    let changes = args.after.is_some() || args.at.is_some() || args.cancel;
    if changes
        && session
            .as_ref()
            .is_some_and(ignite_core::ids::SessionId::is_cli)
    {
        return Reply::text(
            Exit::Usage,
            "refused  only a person plans a machine's shutdown; a pool worker lands or releases \
             its ticket instead",
        );
    }
    let now = ignite_core::traits::Clock::now(&ignite_core::time::SystemClock);
    let offset = ignite_os::system::local_offset_minutes();
    let machine = args
        .machine
        .clone()
        .unwrap_or_else(|| NativeHost.hostname());
    let actor = session.map_or_else(|| "ignite".to_owned(), |id| id.to_string());
    Hub::load(cwd, actor, env)
        .and_then(|hub| execute(&hub, args, &machine, now, offset))
        .unwrap_or_else(Failure::into_reply)
}

fn execute(
    hub: &Hub,
    args: &ShutdownArgs,
    machine: &str,
    now: Timestamp,
    offset: i32,
) -> Result<Reply> {
    let view: FleetView = serde_json::from_str(&hub.get(&["fleet"], &[])?.body).map_err(usage)?;
    let at = match (&args.after, &args.at) {
        (Some(after), _) => Some(now.plus_seconds(parse_duration(after).map_err(usage)?)),
        (None, Some(at)) => Some(parse_moment(at, now, offset).map_err(usage)?),
        (None, None) => None,
    };
    if at.is_none() && !args.cancel {
        return Ok(status(&view.settings, machine, now, offset));
    }
    if args.cancel && view.settings.machine(machine).shutdown.is_none() {
        return Ok(Reply::text(
            Exit::Success,
            format!("nothing  {machine} has no planned shutdown"),
        ));
    }
    let apply = |settings: &mut FleetSettings| match at {
        Some(at) => plan(settings, machine, at, now),
        None => {
            settings.end_shutdown(machine);
        }
    };
    let mut reply = crate::fleet::edit_with(apply, view.settings, |update| {
        serde_json::from_str(&hub.put_versioned(&["fleet"], &json!(update))?.body).map_err(usage)
    })?;
    let saved: FleetSettings = reply
        .json
        .clone()
        .and_then(|json| serde_json::from_value(json).ok())
        .unwrap_or_default();
    reply.text = status(&saved, machine, now, offset).text;
    Ok(reply)
}

/// Sets `machine`'s shutdown for `at`, and drains it at once when the deadline is within the
/// drain. A new deadline for a machine already drained keeps the state it is to get back.
fn plan(settings: &mut FleetSettings, machine: &str, at: Timestamp, now: Timestamp) {
    let setting = settings.machines.entry(machine.to_owned()).or_default();
    let mut shutdown = Shutdown::new(at, now);
    shutdown.resume = setting.shutdown.and_then(|old| old.resume);
    setting.shutdown = Some(shutdown);
    settings.drain_shutdowns(now);
}

fn status(settings: &FleetSettings, machine: &str, now: Timestamp, offset: i32) -> Reply {
    let setting = settings.machine(machine);
    let text = match setting.shutdown {
        Some(shutdown) => format!(
            "shutdown {machine} {}. Its state is {}. `ignite pool list` shows the sessions it \
             still runs, and `ignite shutdown --cancel` withdraws the plan.",
            shutdown.describe(now, offset),
            setting.state
        ),
        None => format!(
            "shutdown {machine} has no planned shutdown. Plan one with `ignite shutdown --in 5m` \
             or `ignite shutdown --at \"monday 7pm\"`."
        ),
    };
    Reply {
        exit: Exit::Success,
        text,
        json: Some(json!({ "machine": machine, "shutdown": setting.shutdown })),
        handle: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ignite_core::fleet::MachineState;

    /// `--in 5m` sets the machine off at once, and a later plan keeps the state to restore.
    #[test]
    fn a_near_shutdown_drains_at_once_and_a_new_deadline_keeps_the_old_state() {
        let now = Timestamp::parse("2026-12-12T06:00:00Z").unwrap();
        let mut settings = FleetSettings::default();
        settings
            .machines
            .entry("cygnus".to_owned())
            .or_default()
            .state = MachineState::ChecksOnly;
        plan(&mut settings, "cygnus", now.plus_seconds(300.0), now);
        assert_eq!(settings.machine("cygnus").state, MachineState::Off);

        plan(&mut settings, "cygnus", now.plus_seconds(600.0), now);
        let shutdown = settings.machine("cygnus").shutdown.unwrap();
        assert_eq!(shutdown.resume, Some(MachineState::ChecksOnly));
        let reply = status(&settings, "cygnus", now, -480);
        assert!(
            reply.text.contains("shuts down at Fri Dec 11 10:10 PM"),
            "{}",
            reply.text
        );

        settings.end_shutdown("cygnus");
        assert_eq!(settings.machine("cygnus").state, MachineState::ChecksOnly);
    }

    /// A plan for Monday leaves the machine working until the drain starts.
    #[test]
    fn a_later_shutdown_leaves_the_machine_working() {
        let now = Timestamp::parse("2026-12-12T06:00:00Z").unwrap();
        let mut settings = FleetSettings::default();
        let monday = parse_moment("monday 7pm", now, -480).unwrap();
        plan(&mut settings, "cygnus", monday, now);
        assert_eq!(settings.machine("cygnus").state, MachineState::Active);
    }
}
