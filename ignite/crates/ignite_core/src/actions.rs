//! Dashboard actions: buttons in the dashboard's settings menu that run a command from
//! `ignite.toml` on one machine, such as building the app and installing it on a device that is
//! paired with that machine.
//!
//! A person presses a button on the private dashboard, and the hub records a run. The named
//! machine's next heartbeat reply carries an [`ActionOrder`] with the run's number. That
//! machine's daemon looks the action up in its own `ignite.toml`, so the hub can only ask for
//! a command the machine already lists. It checks out the newest commit of the branch the
//! action's `ref` names in a worktree kept for that action and runs the command there. The
//! command marks where each step starts by printing a line that begins with [`STEP_PREFIX`].
//! The daemon reports each step, and at the end the outcome and the end of the log, as an
//! [`ActionProgress`]. The hub keeps every run's step times, so the dashboard can estimate how
//! far along a running one is from the last run of the same action that succeeded.
//!
//! An action may also run on a schedule, every so many minutes or once a day at a local time
//! (`every_minutes`, `at`). The hub's upkeep requests those runs as a button press would, with
//! the requester `ignite-schedule` (see [`crate::action_schedule`]).

use serde::{Deserialize, Serialize};

use crate::ids::Commit;
use crate::time::Timestamp;

/// A line of output that starts with this marks the start of a step: the rest of the line is
/// the step's name, such as `ignite-step: Installing`.
pub const STEP_PREFIX: &str = "ignite-step: ";

/// The environment variable the daemon sets to the action's ID while it runs the command, so
/// that a program prints step markers only when someone reads them.
pub const ACTION_ENV: &str = "IGNITE_ACTION";

/// The environment variable that holds the full commit the action's tree is checked out at.
pub const ACTION_COMMIT_ENV: &str = "IGNITE_ACTION_COMMIT";

/// The environment variable that holds the branch the action's `ref` names, by its name in
/// `[repository]` (the value of `staging` or `master`).
pub const ACTION_REF_ENV: &str = "IGNITE_ACTION_REF";

/// The step a run of a `batch` action reports while its command waits for cores.
pub const WAITING_STEP: &str = "Waiting for cores";

/// The most log text a finished run keeps: its last 64 KiB.
pub const LOG_LIMIT: usize = 64 * 1024;

/// How long a machine may go without reporting on a run it took before the hub counts the run
/// as failed. The daemon reports at least once a minute while the command runs.
pub const SILENT_SECONDS: f64 = 300.0;

/// How long a requested run waits for its machine to take it before the hub counts it as
/// failed. Daemons send a heartbeat every few seconds, so a machine that has not taken a run in
/// this time is off or cannot reach the hub.
pub const UNCLAIMED_SECONDS: f64 = 600.0;

/// `[actions]` in `ignite.toml`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Actions {
    /// The heading above the buttons in the settings menu.
    #[serde(default = "default_heading")]
    pub heading: String,
    /// The buttons, in the order the menu shows them.
    #[serde(default)]
    pub run: Vec<Action>,
}

impl Default for Actions {
    fn default() -> Self {
        Actions {
            heading: default_heading(),
            run: Vec::new(),
        }
    }
}

fn default_heading() -> String {
    "Actions".to_owned()
}

/// One button: `[[actions.run]]`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Action {
    /// The action's name in URLs and records, in lowercase letters, digits and hyphens.
    pub id: String,
    /// The button's text.
    pub label: String,
    /// The machine that runs the command, by its name in `[machine.<name>]`.
    pub machine: String,
    /// The program and its arguments, run from the root of the action's worktree. No shell
    /// reads it.
    pub command: Vec<String>,
    /// The steps the command marks with [`STEP_PREFIX`] lines, in order. The first one starts
    /// when the run starts, so the command need not mark it.
    #[serde(default)]
    pub steps: Vec<String>,
    /// How long the command may run before the daemon ends it.
    #[serde(default = "default_limit_minutes")]
    pub limit_minutes: f64,
    /// Run the action every this many minutes, counted from the last request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every_minutes: Option<u32>,
    /// Run the action once a day at this local time of the hub, as `HH:MM`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// The branch whose newest commit the command's tree is at.
    #[serde(rename = "ref", default)]
    pub reference: ActionRef,
    /// Where the command's cores come from.
    #[serde(default)]
    pub class: ActionClass,
}

/// `ref` of an action: the branch the command's tree is checked out at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionRef {
    /// The integration branch, which has every landed change.
    #[default]
    Staging,
    /// The branch of commits that passed tip verification.
    Master,
}

/// `class` of an action.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionClass {
    /// The command starts at once, outside the daemon's core scheduler.
    #[default]
    Default,
    /// The command's cores come from the daemon's scheduler, as for `ignite run --class batch`,
    /// so it does not compete with granted work.
    Batch,
}

/// The minutes after midnight that an `at` of `HH:MM` names, or `None` when it is not a time
/// of day in that form.
pub fn minute_of_day(at: &str) -> Option<u32> {
    let (hour, minute) = at.split_once(':')?;
    let part = |text: &str, max: u32| -> Option<u32> {
        if text.len() != 2 || !text.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        text.parse().ok().filter(|value| *value <= max)
    };
    Some(part(hour, 23)? * 60 + part(minute, 59)?)
}

/// The command that the `ignite.toml` text `text` lists for the action with ID `id`, or `None`
/// when it lists no such action or is not valid TOML.
///
/// The daemon reads this from the tree it checked out for a run, which may be an older commit
/// than the `ignite.toml` it took the action from (an action with `ref = "master"` runs the
/// newest `master` while the action itself may exist only on `staging`). It reads only
/// `actions.run[].id` and `command`, so that an older file whose other sections no longer
/// parse as a [`crate::config::Config`] still answers.
pub fn command_in(text: &str, id: &str) -> Option<Vec<String>> {
    let table: toml::Table = text.parse().ok()?;
    let runs = table.get("actions")?.get("run")?.as_array()?;
    let action = runs
        .iter()
        .find(|run| run.get("id").and_then(toml::Value::as_str) == Some(id))?;
    action
        .get("command")?
        .as_array()?
        .iter()
        .map(|arg| arg.as_str().map(str::to_owned))
        .collect()
}

fn default_limit_minutes() -> f64 {
    60.0
}

impl Actions {
    /// The action with this ID.
    pub fn find(&self, id: &str) -> Option<&Action> {
        self.run.iter().find(|action| action.id == id)
    }

    /// The first problem with the section, as the key and a message.
    pub fn validate(&self, machines: &[&str]) -> Result<(), (String, String)> {
        let fail = |key: String, message: &str| Err((key, message.to_owned()));
        for (index, action) in self.run.iter().enumerate() {
            let key = |field: &str| format!("actions.run[{index}].{field}");
            let id_ok = !action.id.is_empty()
                && action
                    .id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
            if !id_ok {
                return fail(key("id"), "must be lowercase letters, digits and hyphens");
            }
            if self.run[..index].iter().any(|other| other.id == action.id) {
                return fail(key("id"), "is used by an earlier action");
            }
            if action.label.trim().is_empty() {
                return fail(key("label"), "must not be empty");
            }
            if !machines.contains(&action.machine.as_str()) {
                return fail(key("machine"), "must name a [machine.<name>] section");
            }
            if action.command.first().is_none_or(String::is_empty) {
                return fail(key("command"), "must name a program");
            }
            if !(action.limit_minutes.is_finite() && action.limit_minutes > 0.0) {
                return fail(key("limit_minutes"), "must be above zero");
            }
            if action.every_minutes == Some(0) {
                return fail(key("every_minutes"), "must be above zero");
            }
            if let Some(at) = &action.at {
                if action.every_minutes.is_some() {
                    return fail(key("at"), "must not be set with every_minutes");
                }
                if minute_of_day(at).is_none() {
                    return fail(key("at"), "must be a time of day as HH:MM");
                }
            }
        }
        Ok(())
    }
}

/// The step a line of output starts, if it is a step marker.
pub fn step_marker(line: &str) -> Option<&str> {
    let name = line.trim_end().strip_prefix(STEP_PREFIX)?.trim();
    (!name.is_empty()).then_some(name)
}

/// A run the hub asks a machine to start, in a heartbeat's reply. Each is delivered once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionOrder {
    pub run: i64,
    /// The action's ID, which the machine looks up in its own `ignite.toml`.
    pub action: String,
}

/// Where a run is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunState {
    /// Requested, and not yet started by its machine.
    Queued,
    Running,
    Succeeded,
    Failed,
    /// Ended without running the command, because the commit the action's tree was checked
    /// out at does not list the action with the same command in its `ignite.toml` (see
    /// [`command_in`]). That commit's code predates the action, so a failure there would say
    /// nothing about the action. It is no failure and files no ticket.
    Skipped,
}

impl RunState {
    pub fn as_str(self) -> &'static str {
        match self {
            RunState::Queued => "queued",
            RunState::Running => "running",
            RunState::Succeeded => "succeeded",
            RunState::Failed => "failed",
            RunState::Skipped => "skipped",
        }
    }

    pub fn parse(text: &str) -> Option<RunState> {
        [
            RunState::Queued,
            RunState::Running,
            RunState::Succeeded,
            RunState::Failed,
            RunState::Skipped,
        ]
        .into_iter()
        .find(|state| state.as_str() == text)
    }

    /// Whether the run has ended.
    pub fn finished(self) -> bool {
        matches!(
            self,
            RunState::Succeeded | RunState::Failed | RunState::Skipped
        )
    }
}

/// `POST /actions/progress`: a machine's report on a run it took. A report with the same step
/// as the last one only shows the machine is still at work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionProgress {
    pub run: i64,
    pub state: RunState,
    /// The step the command is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// The commit the run builds, once it is checked out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<Commit>,
    /// Why a run failed, in one line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The end of the command's output, with a finished run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log: Option<String>,
}

/// When one step of a run started and ended, by the hub's clock.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepTime {
    pub name: String,
    pub started_at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<Timestamp>,
}

/// One run, as the dashboard shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionRun {
    pub id: i64,
    pub action: String,
    pub machine: String,
    pub requested_by: String,
    pub requested_at: Timestamp,
    pub state: RunState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<Commit>,
    pub steps: Vec<StepTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// One button in [`ActionsView`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActionButton {
    pub id: String,
    pub label: String,
    pub machine: String,
    /// The configured steps.
    pub steps: Vec<String>,
    /// Each step's length in seconds in the last run of this action that succeeded, by name;
    /// empty when none has.
    pub estimate: Vec<(String, f64)>,
    /// The newest run of this action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest: Option<ActionRun>,
}

/// `GET /actions`: what the settings menu shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActionsView {
    pub heading: String,
    pub buttons: Vec<ActionButton>,
    /// The hub's clock, so the page measures elapsed time against it.
    pub now: Timestamp,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(id: &str) -> Action {
        Action {
            id: id.to_owned(),
            label: "Desktop".to_owned(),
            machine: "m1".to_owned(),
            command: vec!["make".to_owned()],
            steps: Vec::new(),
            limit_minutes: 60.0,
            every_minutes: None,
            at: None,
            reference: ActionRef::Staging,
            class: ActionClass::Default,
        }
    }

    #[test]
    fn a_step_marker_names_its_step() {
        assert_eq!(step_marker("ignite-step: Installing\n"), Some("Installing"));
        assert_eq!(step_marker("ignite-step:  "), None);
        assert_eq!(step_marker("building ignite-step: x"), None);
    }

    #[test]
    fn validation_names_the_bad_key() {
        let mut actions = Actions {
            heading: "Install".to_owned(),
            run: vec![action("desktop"), action("ipad")],
        };
        assert_eq!(actions.validate(&["m1"]), Ok(()));
        assert_eq!(
            actions.validate(&["m2"]).unwrap_err().0,
            "actions.run[0].machine"
        );
        actions.run[1].id = "desktop".to_owned();
        assert_eq!(
            actions.validate(&["m1"]).unwrap_err().0,
            "actions.run[1].id"
        );
        actions.run[1].id = "iPad".to_owned();
        assert_eq!(
            actions.validate(&["m1"]).unwrap_err().0,
            "actions.run[1].id"
        );
        actions.run[1].id = "ipad".to_owned();
        actions.run[1].command.clear();
        assert_eq!(
            actions.validate(&["m1"]).unwrap_err().0,
            "actions.run[1].command"
        );
    }

    #[test]
    fn schedule_fields_are_checked() {
        let mut actions = Actions {
            heading: "Install".to_owned(),
            run: vec![action("nightly")],
        };
        actions.run[0].at = Some("02:00".to_owned());
        assert_eq!(actions.validate(&["m1"]), Ok(()));
        actions.run[0].every_minutes = Some(30);
        assert_eq!(
            actions.validate(&["m1"]).unwrap_err().0,
            "actions.run[0].at"
        );
        actions.run[0].at = None;
        assert_eq!(actions.validate(&["m1"]), Ok(()));
        actions.run[0].every_minutes = Some(0);
        assert_eq!(
            actions.validate(&["m1"]).unwrap_err().0,
            "actions.run[0].every_minutes"
        );
        actions.run[0].every_minutes = None;
        for bad in ["24:00", "2:00", "02:60", "0200"] {
            actions.run[0].at = Some(bad.to_owned());
            assert_eq!(
                actions.validate(&["m1"]).unwrap_err().0,
                "actions.run[0].at",
                "{bad}"
            );
        }
    }

    #[test]
    fn ref_and_class_read_from_toml() {
        let read = |text: &str| -> Actions { toml::from_str(text).unwrap() };
        let plain =
            read("[[run]]\nid = \"a\"\nlabel = \"A\"\nmachine = \"m1\"\ncommand = [\"x\"]\n");
        assert_eq!(plain.run[0].reference, ActionRef::Staging);
        assert_eq!(plain.run[0].class, ActionClass::Default);
        let set = read(
            "[[run]]\nid = \"a\"\nlabel = \"A\"\nmachine = \"m1\"\ncommand = [\"x\"]\n\
             ref = \"master\"\nclass = \"batch\"\nat = \"02:00\"\n",
        );
        assert_eq!(set.run[0].reference, ActionRef::Master);
        assert_eq!(set.run[0].class, ActionClass::Batch);
        assert_eq!(set.run[0].at.as_deref(), Some("02:00"));
    }

    #[test]
    fn command_in_reads_one_action_of_an_older_file() {
        let text =
            "[hub]\nretired_key = 1\n\n[[actions.run]]\nid = \"a\"\ncommand = [\"x\", \"y\"]\n";
        assert_eq!(
            command_in(text, "a"),
            Some(vec!["x".to_owned(), "y".to_owned()])
        );
        assert_eq!(command_in(text, "b"), None);
        assert_eq!(command_in("[hub]\n", "a"), None);
        assert_eq!(command_in("not toml [", "a"), None);
    }

    #[test]
    fn skipped_is_finished_and_round_trips() {
        assert!(RunState::Skipped.finished());
        assert_eq!(RunState::parse("skipped"), Some(RunState::Skipped));
    }
}
