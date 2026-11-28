//! Dashboard actions: buttons in the dashboard's settings menu that run a command from
//! `ignite.toml` on one machine, such as building the app and installing it on a device that is
//! paired with that machine.
//!
//! A person presses a button on the private dashboard, and the hub records a run. The named
//! machine's next heartbeat reply carries an [`ActionOrder`] with the run's number. That
//! machine's daemon looks the action up in its own `ignite.toml`, so the hub can only ask for
//! a command the machine already lists. It checks out the newest commit of the integration
//! branch in a worktree of its own and runs the command there. The command marks where each
//! step starts by printing a line that begins with [`STEP_PREFIX`]. The daemon reports each
//! step, and at the end the outcome and the end of the log, as an [`ActionProgress`]. The hub
//! keeps every run's step times, so the dashboard can estimate how far along a running one is
//! from the last run of the same action that succeeded.

use serde::{Deserialize, Serialize};

use crate::ids::Commit;
use crate::time::Timestamp;

/// A line of output that starts with this marks the start of a step: the rest of the line is
/// the step's name, such as `ignite-step: Installing`.
pub const STEP_PREFIX: &str = "ignite-step: ";

/// The environment variable the daemon sets to the action's ID while it runs the command, so
/// that a program prints step markers only when someone reads them.
pub const ACTION_ENV: &str = "IGNITE_ACTION";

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
}

impl RunState {
    pub fn as_str(self) -> &'static str {
        match self {
            RunState::Queued => "queued",
            RunState::Running => "running",
            RunState::Succeeded => "succeeded",
            RunState::Failed => "failed",
        }
    }

    pub fn parse(text: &str) -> Option<RunState> {
        [
            RunState::Queued,
            RunState::Running,
            RunState::Succeeded,
            RunState::Failed,
        ]
        .into_iter()
        .find(|state| state.as_str() == text)
    }

    /// Whether the run has ended.
    pub fn finished(self) -> bool {
        matches!(self, RunState::Succeeded | RunState::Failed)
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
}
