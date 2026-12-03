use std::cell::RefCell;
use std::os::unix::process::ExitStatusExt as _;
use std::process::ExitStatus;

use super::*;

/// Records every `systemctl --user` call and answers each with `status`.
struct Recorder {
    calls: RefCell<Vec<String>>,
    status: i32,
}

impl Recorder {
    fn answering(status: i32) -> Self {
        Recorder {
            calls: RefCell::new(Vec::new()),
            status,
        }
    }

    fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }
}

impl Systemctl for Recorder {
    fn run(&self, args: &[&str]) -> io::Result<Output> {
        self.calls.borrow_mut().push(args.join(" "));
        Ok(Output {
            // A wait status holds the exit code in its second byte.
            status: ExitStatus::from_raw(self.status << 8),
            stdout: Vec::new(),
            stderr: b"Unit not found.".to_vec(),
        })
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = ignite_core::test_files::temp_dir()
        .join(format!("ignite-units-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn environment(name: &str) -> Option<String> {
    match name {
        "PATH" => Some("/home/a/.cargo/bin:/usr/bin".to_owned()),
        "IGNITE_TOKEN" => Some("secret".to_owned()),
        _ => None,
    }
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn installing_the_daemon_writes_enables_and_restarts_its_unit() {
    let recorder = Recorder::answering(0);
    let units = Units {
        dir: scratch("daemon"),
        systemctl: &recorder,
    };
    let program = strings(&["/home/a/.config/ignite/bin/current/ignite", "daemon"]);
    units
        .install(DAEMON_UNIT, Launch::KeepAlive, &program, &environment, &[])
        .unwrap();

    let text = fs::read_to_string(units.path("ignite-daemon.service")).unwrap();
    assert!(
        text.contains("ExecStart=\"/home/a/.config/ignite/bin/current/ignite\" \"daemon\"\n"),
        "{text}"
    );
    assert!(text.contains("Restart=always\n"), "{text}");
    // A restart of the daemon leaves the supervised commands it started running.
    assert!(text.contains("KillMode=process\n"), "{text}");
    assert!(text.contains("WantedBy=default.target\n"), "{text}");
    // A session's own token never reaches the unit.
    assert!(!text.contains("secret"), "{text}");
    assert_eq!(
        recorded_variable(&text, "PATH").as_deref(),
        Some("/home/a/.cargo/bin:/usr/bin")
    );
    assert!(units.installed(DAEMON_UNIT));
    assert_eq!(
        recorder.calls(),
        [
            "daemon-reload",
            "enable ignite-daemon.service",
            "restart ignite-daemon.service"
        ]
    );
}

#[test]
fn the_monitor_runs_once_per_interval_through_a_timer() {
    let recorder = Recorder::answering(0);
    let units = Units {
        dir: scratch("monitor"),
        systemctl: &recorder,
    };
    let program = strings(&["/bin/ignite", "monitor"]);
    units
        .install(
            MONITOR_UNIT,
            Launch::Interval(120),
            &program,
            &environment,
            &[],
        )
        .unwrap();

    let service = fs::read_to_string(units.path("ignite-monitor.service")).unwrap();
    assert!(service.contains("Type=oneshot\n"), "{service}");
    assert!(!service.contains("[Install]"), "{service}");
    let timer = fs::read_to_string(units.path("ignite-monitor.timer")).unwrap();
    assert!(timer.contains("OnUnitActiveSec=120s\n"), "{timer}");
    assert_eq!(
        recorder.calls(),
        [
            "daemon-reload",
            "enable ignite-monitor.timer",
            "restart ignite-monitor.timer"
        ]
    );

    units.uninstall(MONITOR_UNIT).unwrap();
    assert!(!units.path("ignite-monitor.timer").exists());
    assert!(!units.installed(MONITOR_UNIT));
    assert_eq!(
        recorder.calls()[3..],
        [
            "disable --now ignite-monitor.timer",
            "disable --now ignite-monitor.service",
            "daemon-reload"
        ]
    );
}

#[test]
fn the_hub_keeps_its_listen_address_for_a_later_install() {
    let recorder = Recorder::answering(0);
    let units = Units {
        dir: scratch("hub"),
        systemctl: &recorder,
    };
    let listen = vec![("IGNITE_HUB_LISTEN".to_owned(), "127.0.0.1:7345".to_owned())];
    units
        .install(
            HUB_UNIT,
            Launch::KeepAlive,
            &strings(&["/bin/ignite", "hub"]),
            &environment,
            &listen,
        )
        .unwrap();
    assert_eq!(
        units
            .variable(HUB_UNIT, "IGNITE_HUB_LISTEN")
            .unwrap()
            .as_deref(),
        Some("127.0.0.1:7345")
    );
    assert_eq!(units.variable(DAEMON_UNIT, "PATH").unwrap(), None);
}

#[test]
fn quoting_survives_spaces_quotes_percents_and_dollars() {
    let awkward = r#"C:\a "b" 50% $HOME"#;
    let line = format!("Environment={}", quoted(&format!("X={awkward}")));
    assert_eq!(recorded_variable(&line, "X").as_deref(), Some(awkward));
    let unit = service_unit(
        "t",
        Launch::KeepAlive,
        &strings(&["/bin/echo", "$HOME"]),
        &[],
    );
    assert!(
        unit.contains("ExecStart=\"/bin/echo\" \"$$HOME\"\n"),
        "{unit}"
    );
}

#[test]
fn a_failed_systemctl_call_is_an_error_naming_it() {
    let recorder = Recorder::answering(1);
    let units = Units {
        dir: scratch("failed"),
        systemctl: &recorder,
    };
    let error = units
        .install(
            DAEMON_UNIT,
            Launch::KeepAlive,
            &strings(&["/bin/ignite", "daemon"]),
            &environment,
            &[],
        )
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "systemctl --user daemon-reload: Unit not found."
    );
    assert!(!units.active(DAEMON_UNIT).unwrap());
}

#[test]
fn uninstalling_what_was_never_installed_calls_nothing() {
    let recorder = Recorder::answering(0);
    let units = Units {
        dir: scratch("absent"),
        systemctl: &recorder,
    };
    units.uninstall(HUB_UNIT).unwrap();
    assert!(recorder.calls().is_empty());
}
