//! Detecting and recovering a macOS hub launch agent stuck in `EX_CONFIG`.
//!
//! After a `launchctl kickstart -k`, launchd can leave `ignite.hub` registered with no PID and
//! `last exit code = 78: EX_CONFIG` (recording "Unable to get updated LWCR" in the launchd log),
//! so later kickstarts never start the hub. Validating the unchanged property list and running
//! `bootout` followed by `bootstrap` clears that stuck registration.

use std::fs;
use std::io;
use std::path::Path;
use std::process::{Command, Output};

use super::super::HubServiceStatus;
use super::{Launchctl, reload};

/// Validates a launchd property list before unloading and re-registering the job.
pub(super) trait PlistValidator {
    /// Checks that `path` is readable, valid property-list syntax, declares `label`, and has at
    /// least one program argument.
    fn validate(&self, path: &Path, label: &str) -> io::Result<()>;
}

pub(super) struct SystemPlistValidator;

impl PlistValidator for SystemPlistValidator {
    fn validate(&self, path: &Path, label: &str) -> io::Result<()> {
        let bytes = fs::read(path).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!(
                    "cannot read hub launch agent plist {}: {error}",
                    path.display()
                ),
            )
        })?;
        if bytes.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("hub launch agent plist {} is empty", path.display()),
            ));
        }

        let lint = Command::new("/usr/bin/plutil")
            .arg("-lint")
            .arg(path)
            .output()?;
        if !lint.status.success() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "hub launch agent plist {} failed validation: {}",
                    path.display(),
                    plutil_error(&lint)
                ),
            ));
        }

        let recorded_label = extract_plist_string(path, "Label")?;
        if recorded_label != label {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "hub launch agent plist {} has label {recorded_label:?}, expected {label:?}",
                    path.display(),
                ),
            ));
        }

        let program = extract_plist_string(path, "ProgramArguments.0")?;
        if program.trim().is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "hub launch agent plist {} has an empty ProgramArguments[0]",
                    path.display()
                ),
            ));
        }

        Ok(())
    }
}

/// Reads the string at `key` from `path` with `plutil -extract`, failing with `InvalidData` when
/// the key is missing or not a string.
fn extract_plist_string(path: &Path, key: &str) -> io::Result<String> {
    let output = Command::new("/usr/bin/plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(path)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "hub launch agent plist {} is missing {key}: {}",
                path.display(),
                plutil_error(&output)
            ),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .trim_end_matches('\n')
        .to_owned())
}

fn plutil_error(output: &Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if !stderr.is_empty() {
        return stderr;
    }
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if !stdout.is_empty() {
        return stdout;
    }
    format!("exit status {}", output.status)
}

/// Queries `launchctl print <domain>/<label>` and parses whether the job is registered, has a
/// running PID, and last exited with `EX_CONFIG`.
pub(super) fn hub_status(
    launchctl: &dyn Launchctl,
    domain: &str,
    label: &str,
) -> io::Result<HubServiceStatus> {
    let target = format!("{domain}/{label}");
    let printed = launchctl.run(&["print", &target])?;
    if !printed.status.success() {
        return Ok(HubServiceStatus::default());
    }
    Ok(parse_print_status(&String::from_utf8_lossy(
        &printed.stdout,
    )))
}

/// Parses the stdout of a successful `launchctl print <domain>/<label>` call.
pub(super) fn parse_print_status(stdout: &str) -> HubServiceStatus {
    let mut has_pid = false;
    let mut config_failed = false;
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("pid =")
            && rest.trim().parse::<u32>().is_ok_and(|pid| pid > 0)
        {
            has_pid = true;
        }
        if is_ex_config_exit(trimmed) {
            config_failed = true;
        }
    }
    HubServiceStatus {
        registered: true,
        has_pid,
        config_failed,
    }
}

/// Whether a `launchctl print` line reports `EX_CONFIG` (exit code 78) as the last exit code.
fn is_ex_config_exit(trimmed: &str) -> bool {
    let Some(value) = trimmed.strip_prefix("last exit code =") else {
        return false;
    };
    let value = value.trim();
    value.contains("EX_CONFIG")
        || value
            .split(|c: char| !c.is_ascii_digit())
            .next()
            .is_some_and(|code| code == "78")
}

/// Validates the installed property list at `path` and then unloads and re-registers `label` in
/// `domain` without modifying the file. Returns a diagnostic error without calling `bootout` when
/// validation fails.
pub(super) fn reregister(
    launchctl: &dyn Launchctl,
    validator: &dyn PlistValidator,
    domain: &str,
    label: &str,
    path: &Path,
) -> io::Result<()> {
    validator.validate(path, label)?;
    reload(launchctl, domain, label, path)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::os::unix::process::ExitStatusExt;
    use std::path::PathBuf;
    use std::process::ExitStatus;
    use std::time::Duration;

    use super::super::{HUB_LABEL, Launch, plist};
    use super::*;

    struct FakeLaunchctl {
        prints: RefCell<VecDeque<(i32, String)>>,
        calls: RefCell<Vec<String>>,
    }

    impl FakeLaunchctl {
        fn new(prints: &[(i32, &str)]) -> Self {
            Self {
                prints: RefCell::new(
                    prints
                        .iter()
                        .map(|(code, out)| (*code, (*out).to_owned()))
                        .collect(),
                ),
                calls: RefCell::new(Vec::new()),
            }
        }
    }

    impl Launchctl for FakeLaunchctl {
        fn run(&self, args: &[&str]) -> io::Result<Output> {
            self.calls.borrow_mut().push(args[0].to_owned());
            let (code, stdout) = if args[0] == "print" {
                let mut prints = self.prints.borrow_mut();
                if prints.len() > 1 {
                    prints.pop_front().unwrap()
                } else {
                    prints
                        .front()
                        .cloned()
                        .unwrap_or_else(|| (113, String::new()))
                }
            } else {
                (0, String::new())
            };
            Ok(Output {
                status: ExitStatus::from_raw(code << 8),
                stdout: stdout.into_bytes(),
                stderr: Vec::new(),
            })
        }

        fn sleep(&self, _duration: Duration) {}
    }

    fn temp_plist(name: &str) -> PathBuf {
        ignite_core::test_files::temp_dir().join(format!(
            "ignite-recovery-{name}-{}.plist",
            std::process::id()
        ))
    }

    #[test]
    fn parse_print_status_detects_registered_no_pid_ex_config() {
        let output = "\
gui/501/ignite.hub = {
\tactive count = 0
\tstate = not running
\tlast exit code = 78: EX_CONFIG
}
";
        let status = parse_print_status(output);
        assert_eq!(
            status,
            HubServiceStatus {
                registered: true,
                has_pid: false,
                config_failed: true,
            }
        );
        assert!(status.stuck_in_config_failure());
    }

    #[test]
    fn parse_print_status_treats_running_job_with_pid_as_not_stuck() {
        let output = "\
gui/501/ignite.hub = {
\tactive count = 1
\tstate = running
\tpid = 48123
\tlast exit code = 78: EX_CONFIG
}
";
        let status = parse_print_status(output);
        assert!(status.registered);
        assert!(status.has_pid);
        assert!(!status.stuck_in_config_failure());
    }

    #[test]
    fn parse_print_status_ignores_non_config_exit_codes() {
        for exit_line in [
            "last exit code = 0",
            "last exit code = 1",
            "last exit code = 780",
            "last exit code = (never exited)",
        ] {
            let output = format!("gui/501/ignite.hub = {{\n\t{exit_line}\n}}\n");
            let status = parse_print_status(&output);
            assert!(!status.config_failed, "{exit_line}");
            assert!(!status.stuck_in_config_failure(), "{exit_line}");
        }
    }

    #[test]
    fn hub_status_returns_unregistered_when_print_fails() {
        let launchctl = FakeLaunchctl::new(&[(113, "")]);
        let status = hub_status(&launchctl, "gui/501", HUB_LABEL).unwrap();
        assert_eq!(status, HubServiceStatus::default());
        assert!(!status.stuck_in_config_failure());
    }

    #[test]
    fn reregister_validates_and_reloads_unchanged_plist() {
        let path = temp_plist("valid");
        let program = ["/opt/ignite/bin/current".to_owned(), "hub".to_owned()];
        let environment = [("IGNITE_HUB_LISTEN".to_owned(), "127.0.0.1:7345".to_owned())];
        let content = plist(
            HUB_LABEL,
            Launch::KeepAlive,
            &program,
            &environment,
            Path::new("/tmp/ignite.hub.log"),
        );
        fs::write(&path, &content).unwrap();
        let launchctl = FakeLaunchctl::new(&[(113, ""), (0, "")]);
        reregister(
            &launchctl,
            &SystemPlistValidator,
            "gui/501",
            HUB_LABEL,
            &path,
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), content);
        let _ = fs::remove_file(&path);
        assert_eq!(
            *launchctl.calls.borrow(),
            ["bootout", "print", "bootstrap", "print"]
        );
    }

    #[test]
    fn reregister_rejects_malformed_plist_without_unloading() {
        let path = temp_plist("malformed");
        fs::write(&path, "<plist><dict><key>Label</key>").unwrap();
        let launchctl = FakeLaunchctl::new(&[]);
        let error = reregister(
            &launchctl,
            &SystemPlistValidator,
            "gui/501",
            HUB_LABEL,
            &path,
        )
        .unwrap_err();
        let _ = fs::remove_file(&path);
        assert!(error.to_string().contains("failed validation"), "{error}");
        assert!(launchctl.calls.borrow().is_empty());
    }

    #[test]
    fn reregister_rejects_missing_plist_without_unloading() {
        let path = temp_plist("missing");
        let _ = fs::remove_file(&path);
        let launchctl = FakeLaunchctl::new(&[]);
        let error = reregister(
            &launchctl,
            &SystemPlistValidator,
            "gui/501",
            HUB_LABEL,
            &path,
        )
        .unwrap_err();
        assert!(error.to_string().contains("cannot read"), "{error}");
        assert!(launchctl.calls.borrow().is_empty());
    }

    #[test]
    fn reregister_rejects_wrong_label_without_unloading() {
        let path = temp_plist("wrong-label");
        let program = ["/opt/ignite/bin/current".to_owned(), "hub".to_owned()];
        let content = plist(
            "ignite.daemon",
            Launch::KeepAlive,
            &program,
            &[],
            Path::new("/tmp/ignite.hub.log"),
        );
        fs::write(&path, &content).unwrap();
        let launchctl = FakeLaunchctl::new(&[]);
        let error = reregister(
            &launchctl,
            &SystemPlistValidator,
            "gui/501",
            HUB_LABEL,
            &path,
        )
        .unwrap_err();
        let _ = fs::remove_file(&path);
        assert!(error.to_string().contains("expected"), "{error}");
        assert!(launchctl.calls.borrow().is_empty());
    }
}
