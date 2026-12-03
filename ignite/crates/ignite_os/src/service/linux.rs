//! The Linux half of `service`: systemd user units in `~/.config/systemd/user` that start the
//! daemon at login and restart it if it exits. The monitor is a oneshot unit run by a timer, and
//! on the hub's machine the hub is a unit of its own. `ignite install` also asks `loginctl` to
//! keep the user's manager running without a login session, so a fleet machine's daemon starts
//! at boot.
//!
//! A machine with no systemd user manager, such as a cloud container that someone else starts
//! and stops, has no login service: there installing does nothing and the monitor is
//! unsupported, as before Linux had units.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use super::Service;
use crate::Native;

/// The daemon's unit, which `systemctl --user` names with `.service` added.
const DAEMON_UNIT: &str = "ignite-daemon";
/// The monitor's unit, with a timer of the same name.
const MONITOR_UNIT: &str = "ignite-monitor";
/// The hub's unit, on the hub's machine only.
const HUB_UNIT: &str = "ignite-hub";

/// The installer's environment variables that every unit keeps. The user manager starts a unit
/// with its own short `PATH`, where the daemon finds no `cargo`, `uv` or `just` from the user's
/// home, and with none of the `IGNITE_*` settings. `IGNITE_SESSION` and `IGNITE_TOKEN` belong to
/// one session and stay out. The hub's listen addresses go only to the hub's unit, as on macOS.
const KEPT_VARIABLES: &[&str] = &["PATH", "IGNITE_HOME"];

/// Seconds the monitor's run may take before the user manager stops it. The timer starts no run
/// while one is still going, so a run that hung would otherwise end the monitoring for good.
const MONITOR_TIMEOUT_S: u32 = 600;

/// How a unit runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Launch {
    /// At login, and again whenever it exits.
    KeepAlive,
    /// Once at login and then every this many seconds after the last run started, through a
    /// timer.
    Interval(u32),
}

/// Runs `systemctl --user`, or stands in for it in the tests.
trait Systemctl {
    fn run(&self, args: &[&str]) -> io::Result<Output>;
}

struct UserSystemctl;

impl Systemctl for UserSystemctl {
    fn run(&self, args: &[&str]) -> io::Result<Output> {
        Command::new("systemctl")
            .arg("--user")
            .args(args)
            .stdin(Stdio::null())
            .output()
    }
}

/// The user's units: the folder that holds them and the `systemctl` that loads them.
struct Units<'a> {
    dir: PathBuf,
    systemctl: &'a dyn Systemctl,
}

impl Units<'static> {
    /// The user's units, or `None` where no systemd user manager answers.
    fn of_user() -> io::Result<Option<Self>> {
        // `show-environment` fails at once when there is no manager to connect to.
        let answers = UserSystemctl
            .run(&["show-environment"])
            .is_ok_and(|out| out.status.success());
        if !answers {
            return Ok(None);
        }
        let config = match std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
            Some(dir) => PathBuf::from(dir),
            None => home()?.join(".config"),
        };
        Ok(Some(Units {
            dir: config.join("systemd").join("user"),
            systemctl: &UserSystemctl,
        }))
    }
}

impl Units<'_> {
    fn path(&self, file: &str) -> PathBuf {
        self.dir.join(file)
    }

    /// Writes the unit `name` (and its timer, for [`Launch::Interval`]), enables it and starts
    /// it again, replacing an earlier registration. The unit starts with the [`KEPT_VARIABLES`]
    /// that `environment` sets and with `extra`.
    fn install(
        &self,
        name: &str,
        launch: Launch,
        program: &[String],
        environment: &dyn Fn(&str) -> Option<String>,
        extra: &[(String, String)],
    ) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let mut variables: Vec<(String, String)> = KEPT_VARIABLES
            .iter()
            .filter_map(|name| Some(((*name).to_owned(), environment(name)?)))
            .collect();
        variables.extend(extra.iter().cloned());
        let service = format!("{name}.service");
        fs::write(
            self.path(&service),
            service_unit(name, launch, program, &variables),
        )?;
        let started = match launch {
            Launch::KeepAlive => service,
            Launch::Interval(seconds) => {
                let timer = format!("{name}.timer");
                fs::write(self.path(&timer), timer_unit(name, seconds))?;
                timer
            }
        };
        self.systemctl(&["daemon-reload"])?;
        self.systemctl(&["enable", &started])?;
        self.systemctl(&["restart", &started])
    }

    /// Stops, disables and deletes the unit `name` and its timer, where they exist.
    fn uninstall(&self, name: &str) -> io::Result<()> {
        let files = [format!("{name}.timer"), format!("{name}.service")];
        let present: Vec<&String> = files.iter().filter(|f| self.path(f).exists()).collect();
        if present.is_empty() {
            return Ok(());
        }
        for file in &present {
            self.systemctl(&["disable", "--now", file])?;
            fs::remove_file(self.path(file))?;
        }
        self.systemctl(&["daemon-reload"])
    }

    fn installed(&self, name: &str) -> bool {
        self.path(&format!("{name}.service")).exists()
    }

    fn active(&self, name: &str) -> io::Result<bool> {
        let out = self
            .systemctl
            .run(&["is-active", "--quiet", &format!("{name}.service")])?;
        Ok(out.status.success())
    }

    fn restart(&self, name: &str) -> io::Result<()> {
        self.systemctl(&["restart", &format!("{name}.service")])
    }

    /// The value of `variable` that the unit `name` starts with, if it is installed and sets it.
    fn variable(&self, name: &str, variable: &str) -> io::Result<Option<String>> {
        match fs::read_to_string(self.path(&format!("{name}.service"))) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
            Ok(text) => Ok(recorded_variable(&text, variable)),
        }
    }

    fn systemctl(&self, args: &[&str]) -> io::Result<()> {
        let out = self.systemctl.run(args)?;
        if out.status.success() {
            return Ok(());
        }
        let error = String::from_utf8_lossy(&out.stderr);
        Err(io::Error::other(format!(
            "systemctl --user {}: {}",
            args.join(" "),
            error.trim()
        )))
    }
}

impl Service for Native {
    fn install(&self, executable: &Path, args: &[String]) -> io::Result<()> {
        let Some(units) = Units::of_user()? else {
            return Ok(());
        };
        units.install(
            DAEMON_UNIT,
            Launch::KeepAlive,
            &program(executable, args),
            &|name| std::env::var(name).ok(),
            &[],
        )?;
        keep_manager_without_login();
        Ok(())
    }

    fn uninstall(&self) -> io::Result<()> {
        let Some(units) = Units::of_user()? else {
            return Ok(());
        };
        units.uninstall(MONITOR_UNIT)?;
        units.uninstall(HUB_UNIT)?;
        units.uninstall(DAEMON_UNIT)
    }

    fn is_installed(&self) -> io::Result<bool> {
        Ok(Units::of_user()?.is_some_and(|units| units.installed(DAEMON_UNIT)))
    }

    fn install_monitor(&self, executable: &Path, args: &[String]) -> io::Result<()> {
        let units = Units::of_user()?.ok_or_else(super::unsupported)?;
        units.install(
            MONITOR_UNIT,
            Launch::Interval(super::MONITOR_INTERVAL_S),
            &program(executable, args),
            &|name| std::env::var(name).ok(),
            &[],
        )
    }

    fn daemon_running(&self) -> io::Result<bool> {
        Units::of_user()?
            .ok_or_else(super::unsupported)?
            .active(DAEMON_UNIT)
    }

    fn kickstart_daemon(&self) -> io::Result<()> {
        Units::of_user()?
            .ok_or_else(super::unsupported)?
            .restart(DAEMON_UNIT)
    }

    fn install_hub(
        &self,
        executable: &Path,
        args: &[String],
        environment: &[(String, String)],
    ) -> io::Result<()> {
        let units = Units::of_user()?.ok_or_else(super::unsupported)?;
        units.install(
            HUB_UNIT,
            Launch::KeepAlive,
            &program(executable, args),
            &|name| std::env::var(name).ok(),
            environment,
        )
    }

    fn hub_installed(&self) -> io::Result<bool> {
        Ok(Units::of_user()?.is_some_and(|units| units.installed(HUB_UNIT)))
    }

    fn kickstart_hub(&self) -> io::Result<()> {
        Units::of_user()?
            .ok_or_else(super::unsupported)?
            .restart(HUB_UNIT)
    }

    fn recorded_variable(&self, name: &str) -> io::Result<Option<String>> {
        let Some(units) = Units::of_user()? else {
            return Ok(None);
        };
        let unit = if units.installed(HUB_UNIT) {
            HUB_UNIT
        } else {
            DAEMON_UNIT
        };
        units.variable(unit, name)
    }

    /// `systemctl reboot`, which polkit allows the user of an active local session without a
    /// password.
    fn restart_machine(&self) -> io::Result<()> {
        let output = Command::new("systemctl")
            .arg("reboot")
            .stdin(Stdio::null())
            .output()?;
        if output.status.success() {
            return Ok(());
        }
        let error = String::from_utf8_lossy(&output.stderr);
        Err(io::Error::other(format!(
            "systemctl reboot: {}",
            error.trim()
        )))
    }
}

/// Asks `loginctl` to keep the user's manager, and so the daemon, running while the user has no
/// login session, from boot. Polkit lets users set this for themselves; where it refuses, the
/// daemon still runs while the user is logged in, so the failure is only reported.
fn keep_manager_without_login() {
    let lingering = Command::new("loginctl")
        .arg("enable-linger")
        .stdin(Stdio::null())
        .output();
    match lingering {
        Ok(out) if out.status.success() => {}
        Ok(out) => eprintln!(
            "ignite: the daemon runs only while you are logged in: loginctl enable-linger: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ),
        Err(error) => eprintln!(
            "ignite: the daemon runs only while you are logged in: loginctl enable-linger: {error}"
        ),
    }
}

fn program(executable: &Path, args: &[String]) -> Vec<String> {
    let mut program = vec![executable.to_string_lossy().into_owned()];
    program.extend(args.iter().cloned());
    program
}

fn home() -> io::Result<PathBuf> {
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))
}

/// `text` as one double-quoted word of a unit file: systemd removes the quotes and the
/// backslashes before `"` and `\`, and expands `%` specifiers, so a `%` is doubled.
fn quoted(text: &str) -> String {
    let escaped = text
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%");
    format!("\"{escaped}\"")
}

/// The text inside [`quoted`]'s quotes, as systemd reads it.
fn unquoted(word: &str) -> Option<String> {
    let inner = word.strip_prefix('"')?.strip_suffix('"')?;
    let mut text = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => text.push(chars.next()?),
            '%' => text.push(chars.next().filter(|next| *next == '%')?),
            other => text.push(other),
        }
    }
    Some(text)
}

/// The `.service` unit for `program`. `ExecStart` quotes each argument, and `$` is doubled
/// because systemd expands `$NAME` there.
fn service_unit(
    name: &str,
    launch: Launch,
    program: &[String],
    environment: &[(String, String)],
) -> String {
    let command: Vec<String> = program
        .iter()
        .map(|argument| quoted(argument).replace('$', "$$"))
        .collect();
    let mut variables = String::new();
    for (key, value) in environment {
        let _ = writeln!(
            variables,
            "Environment={}",
            quoted(&format!("{key}={value}"))
        );
    }
    let (kind, install) = match launch {
        Launch::KeepAlive => (
            "Restart=always\nRestartSec=5\n".to_owned(),
            "\n[Install]\nWantedBy=default.target\n",
        ),
        Launch::Interval(_) => (
            format!("Type=oneshot\nTimeoutStartSec={MONITOR_TIMEOUT_S}\n"),
            "",
        ),
    };
    // `KillMode=process`: when the unit stops, or its main process exits, systemd ends only the
    // main process. Its default, `control-group`, ends every process the unit ever started,
    // whatever its process group, so each daemon restart into a new release killed every
    // supervisor, verb process and command on the machine, which are meant to outlive it. The
    // monitor's detached processes, such as the justiciar it starts, outlive its oneshot run
    // the same way.
    format!(
        "# Written by `ignite install`; running it again replaces this file.\n\
         [Unit]\n\
         Description=Ignite {name}\n\
         \n\
         [Service]\n\
         ExecStart={}\n\
         KillMode=process\n\
         {variables}{kind}{install}",
        command.join(" ")
    )
}

/// The timer that starts `name.service` when the timer starts and every `seconds` after the
/// last run started.
fn timer_unit(name: &str, seconds: u32) -> String {
    format!(
        "# Written by `ignite install`; running it again replaces this file.\n\
         [Unit]\n\
         Description=Ignite {name} every {seconds} s\n\
         \n\
         [Timer]\n\
         OnActiveSec=0\n\
         OnUnitActiveSec={seconds}s\n\
         \n\
         [Install]\n\
         WantedBy=timers.target\n"
    )
}

/// The value of `name` in the `Environment=` lines that [`service_unit`] writes.
fn recorded_variable(text: &str, name: &str) -> Option<String> {
    text.lines()
        .filter_map(|line| unquoted(line.strip_prefix("Environment=")?))
        .find_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            (key == name).then(|| value.to_owned())
        })
}

#[cfg(test)]
#[path = "linux_tests.rs"]
mod tests;
