use super::*;
use clap::CommandFactory;

#[test]
fn the_definition_is_consistent() {
    Cli::command().debug_assert();
}

#[test]
fn help_lists_every_agent_verb() {
    let help = Cli::command().render_help().to_string();
    for verb in [
        "start", "test", "check", "sync", "land", "run", "ticket", "why", "status", "doctor",
        "prime", "wait",
    ] {
        assert!(
            help.lines().any(|l| l.trim_start().starts_with(verb)),
            "{verb} in {help}"
        );
    }
    assert!(
        !help.contains("rustc-wrap"),
        "hidden subcommands stay hidden"
    );
}

#[test]
fn show_is_a_top_level_shorthand_for_ticket_show() {
    let cli = Cli::try_parse_from(["ignite", "show", "C-1", "--comments"]).unwrap();
    let Command::Show { ids, comments, .. } = cli.command else {
        panic!("not show");
    };
    assert_eq!(ids, ["C-1"]);
    assert!(comments);
}

#[test]
fn list_is_a_top_level_shorthand_for_ticket_list() {
    let cli = Cli::try_parse_from([
        "ignite",
        "list",
        "--open",
        "--label",
        "regression",
        "--status",
        "open",
    ])
    .unwrap();
    let Command::List {
        label,
        status,
        open,
        all,
        ..
    } = cli.command
    else {
        panic!("not list");
    };
    assert_eq!(label, ["regression"]);
    assert_eq!(status.as_deref(), Some("open"));
    assert!(open && !all);
}

#[test]
fn hub_serves_without_a_subcommand_and_restores_with_one() {
    let parse = |line: &str| {
        Cli::try_parse_from(line.split_whitespace())
            .unwrap()
            .command
    };
    assert!(matches!(
        parse("ignite hub"),
        Command::Hub { command: None }
    ));
    assert!(matches!(
        parse("ignite hub restore --from-mirror --at 2026-11-18T10:00:00Z --actor rogue"),
        Command::Hub {
            command: Some(HubCommand::Restore {
                at: Some(_),
                actor: Some(_),
                ..
            })
        }
    ));
    assert!(Cli::try_parse_from(["ignite", "hub", "restore"]).is_err());
}

#[test]
fn land_needs_no_message() {
    let parsed = Cli::try_parse_from(["ignite", "land"]).unwrap().command;
    assert!(matches!(parsed, Command::Land { note: None, .. }));
    let parsed = Cli::try_parse_from(["ignite", "land", "-m", "n"])
        .unwrap()
        .command;
    assert!(matches!(parsed, Command::Land { note: Some(_), .. }));
    let parsed = Cli::try_parse_from([
        "ignite",
        "land",
        "--retire-check",
        "unit:a",
        "--retire-check",
        "unit:b",
    ])
    .unwrap()
    .command;
    assert!(matches!(
        parsed,
        Command::Land { retire_checks, .. } if retire_checks == ["unit:a", "unit:b"]
    ));
}

#[test]
fn detach_before_run_keeps_the_child_arguments() {
    let raw = ["ignite", "--detach", "run", "--", "command", "--detach"].map(str::to_owned);
    let cli = Cli::try_parse_from(&raw).unwrap();
    assert!(cli.detach);
    let request = crate::client::request(cli.command.verb(), &raw, PathBuf::default(), None);
    assert_eq!(request.args, ["--", "command", "--detach"]);

    let raw = ["ignite", "--detach", "status"].map(str::to_owned);
    let cli = Cli::try_parse_from(&raw).unwrap();
    assert_eq!(
        crate::answer(&cli, &raw).exit,
        ignite_core::protocol::client::Exit::Usage
    );
}

#[test]
fn a_landings_only_declaration_passes_the_flag_to_the_daemon() {
    let raw = ["ignite", "emergency", "declare", "TJUS1", "--landings-only"].map(str::to_owned);
    let cli = Cli::try_parse_from(&raw).unwrap();
    assert!(matches!(
        &cli.command,
        Command::Emergency {
            command: Some(crate::emergency::EmergencyCommand::Declare {
                ticket,
                landings_only: true,
            }),
        } if ticket == "TJUS1"
    ));
    let request = crate::client::request(cli.command.verb(), &raw, PathBuf::default(), None);
    assert_eq!(request.args, ["declare", "TJUS1", "--landings-only"]);
}

/// `ignite pool usage` reaches the daemon's `pool` verb, which prints the plan's usage.
#[test]
fn parses_pool_usage() {
    assert!(matches!(
        Cli::try_parse_from(["ignite", "pool", "usage"])
            .unwrap()
            .command,
        Command::Pool {
            command: PoolCommand::Usage
        }
    ));
}

/// `ignite pool shed` reaches the daemon's `pool` verb with its flags as written.
#[test]
fn parses_pool_shed() {
    let raw = ["ignite", "pool", "shed", "--machine", "jarvis", "--to", "3"].map(str::to_owned);
    let cli = Cli::try_parse_from(&raw).unwrap();
    assert!(matches!(
        &cli.command,
        Command::Pool {
            command: PoolCommand::Shed { machine: Some(machine), to: Some(3) }
        } if machine == "jarvis"
    ));
    let request = crate::client::request(cli.command.verb(), &raw, PathBuf::default(), None);
    assert_eq!(request.args, ["shed", "--machine", "jarvis", "--to", "3"]);
}

/// `ignite pool stop` reaches the daemon's `pool` verb with its flags as written.
#[test]
fn parses_pool_stop() {
    let raw = [
        "ignite",
        "pool",
        "stop",
        "T.1",
        "--discard",
        "-m",
        "wrong model",
    ]
    .map(str::to_owned);
    let cli = Cli::try_parse_from(&raw).unwrap();
    assert!(matches!(
        &cli.command,
        Command::Pool {
            command: PoolCommand::Stop { target, reason, discard: true, park: false }
        } if target == "T.1" && reason == "wrong model"
    ));
    let request = crate::client::request(cli.command.verb(), &raw, PathBuf::default(), None);
    assert_eq!(
        request.args,
        ["stop", "T.1", "--discard", "-m", "wrong model"]
    );
    assert!(
        Cli::try_parse_from(["ignite", "pool", "stop", "T.1"]).is_err(),
        "a reason is required"
    );
}

#[test]
fn parses_the_documented_commands() {
    let parse = |line: &str| {
        Cli::try_parse_from(line.split_whitespace())
            .unwrap()
            .command
    };
    assert!(
        matches!(parse("ignite stop L-2"), Command::Stop { handle, force: false } if handle == "L-2")
    );
    assert!(matches!(
        parse("ignite start Tq44s.9.48 --reservation 7f3a"),
        Command::Start { ticket, reservation: Some(code), .. } if ticket == "Tq44s.9.48" && code == "7f3a"
    ));
    assert!(matches!(
        parse("ignite release -m blocked --needs person"),
        Command::Release { note: Some(_), needs: Some(needs), await_tip: false, hold_until: None } if needs == "person"
    ));
    assert!(
        matches!(parse("ignite close -m obsolete"), Command::Close { reason, allow_off_checks: false, discard: false } if reason == "obsolete")
    );
    let Command::Run {
        class,
        ticket,
        command,
        ..
    } = parse("ignite run --class batch --ticket Tix1t.12 -- just tournament --games 2000")
    else {
        panic!("not run");
    };
    assert_eq!(class, ClassArg::Batch);
    assert_eq!(ticket.as_deref(), Some("Tix1t.12"));
    assert_eq!(command, ["just", "tournament", "--games", "2000"]);
    assert!(matches!(
        parse("ignite tell --all Skip"),
        Command::Tell { all: true, now: false, words } if words == ["Skip"]
    ));
    assert!(matches!(
        parse("ignite pool pause --all"),
        Command::Pool {
            command: PoolCommand::Pause {
                all: true,
                except_holding_master: false
            }
        }
    ));
    assert!(matches!(
        parse("ignite pool pause --all --except-holding-master"),
        Command::Pool {
            command: PoolCommand::Pause {
                all: true,
                except_holding_master: true
            }
        }
    ));
    assert!(Cli::try_parse_from(["ignite", "pool", "pause", "--except-holding-master"]).is_err());
    assert!(
        Cli::try_parse_from(["ignite", "pool", "resume", "--all", "--emergency", "T"]).is_err()
    );
    assert!(matches!(
        parse("ignite trees evict tree-05 --force"),
        Command::Trees {
            command: TreesCommand::Evict { tree, force: true }
        } if tree == "tree-05"
    ));
    assert!(matches!(
        parse("ignite status --admission"),
        Command::Status {
            admission: true,
            ..
        }
    ));
    assert!(matches!(
        parse("ignite rustc-wrap rustc --crate-name x"),
        Command::RustcWrap(Passthrough { args }) if args.len() == 3
    ));
    assert!(matches!(
        parse("ignite internal selftest"),
        Command::Internal {
            command: InternalCommand::Selftest
        }
    ));
    assert!(Cli::try_parse_from(["ignite", "ticket", "create", "x", "-p", "P7"]).is_err());
}

#[test]
fn parses_ticket_create_with_a_review_follow_up() {
    let cli = Cli::try_parse_from(
        "ignite ticket create Split -p P2 --parent Tig9a --labels tier:opus --deps Tig9a.1 \
         --block-held-review --independent"
            .split_whitespace(),
    )
    .unwrap();
    let Command::Ticket { command } = cli.command else {
        panic!("not ticket");
    };
    let TicketCommand::Create {
        fields,
        labels,
        deps,
        block_held_review,
        independent,
        ..
    } = *command
    else {
        panic!("not ticket create");
    };
    assert_eq!(fields.priority, Some(2));
    assert!(block_held_review && independent);
    assert_eq!(
        (labels, deps),
        (vec!["tier:opus".to_owned()], vec!["Tig9a.1".to_owned()])
    );
}

#[test]
fn release_accepts_await_tip() {
    let cli = Cli::try_parse_from(["ignite", "release", "--await-tip", "-m", "verifying"]).unwrap();
    assert!(matches!(
        cli.command,
        Command::Release {
            note: Some(_),
            needs: None,
            await_tip: true,
            hold_until: None,
        }
    ));
}

#[test]
fn release_accepts_a_hold_but_not_with_await_tip() {
    let cli = Cli::try_parse_from([
        "ignite",
        "release",
        "--hold-until",
        "freeze",
        "-m",
        "paused",
    ])
    .unwrap();
    assert!(matches!(
        cli.command,
        Command::Release { hold_until: Some(hold), .. } if hold == "freeze"
    ));
    let both = [
        "ignite",
        "release",
        "--await-tip",
        "--hold-until",
        "freeze",
        "-m",
        "x",
    ];
    assert!(Cli::try_parse_from(both).is_err());
}

#[test]
fn parses_a_forced_stop() {
    let line = ["ignite", "stop", "T-3", "--force"];
    assert!(matches!(
        Cli::try_parse_from(line).unwrap().command,
        Command::Stop { handle, force: true } if handle == "T-3"
    ));
}

#[test]
fn parses_the_cli_turn_command_with_the_program_untouched() {
    let line = [
        "ignite", "internal", "cli-turn", "--home", "/h", "--", "claude", "-p", "--model", "m",
    ];
    assert!(matches!(
        Cli::try_parse_from(line).unwrap().command,
        Command::Internal {
            command: InternalCommand::CliTurn { home, command }
        } if home == std::path::Path::new("/h") && command == ["claude", "-p", "--model", "m"]
    ));
}

#[test]
fn parses_the_verb_process_command() {
    let turn = Cli::try_parse_from([
        "ignite",
        "internal",
        "justiciar-turn",
        "/h/j.lock",
        "/h/j-1.log",
        "claude",
        "-p",
        "--model",
        "opus",
    ])
    .unwrap();
    let Command::Internal {
        command: InternalCommand::JusticiarTurn { lock, log, command },
    } = turn.command
    else {
        panic!("not a justiciar turn");
    };
    assert_eq!(
        (lock.to_str(), log.to_str()),
        (Some("/h/j.lock"), Some("/h/j-1.log"))
    );
    assert_eq!(command, ["claude", "-p", "--model", "opus"]);
    let line = ["ignite", "internal", "verb", "L-6"];
    assert!(matches!(
        Cli::try_parse_from(line).unwrap().command,
        Command::Internal {
            command: InternalCommand::Verb { handle, cloud: false }
        } if handle == "L-6"
    ));
    assert!(matches!(
        Cli::try_parse_from(["ignite", "internal", "verb", "L-6", "--cloud"])
            .unwrap()
            .command,
        Command::Internal {
            command: InternalCommand::Verb { handle, cloud: true }
        } if handle == "L-6"
    ));
    assert!(matches!(
        Cli::try_parse_from(["ignite", "internal", "restart"])
            .unwrap()
            .command,
        Command::Internal {
            command: InternalCommand::Restart
        }
    ));
}

#[test]
fn tell_takes_now() {
    let line = "ignite tell --now T.1 Stop";
    assert!(matches!(
        Cli::try_parse_from(line.split_whitespace()).unwrap().command,
        Command::Tell { all: false, now: true, words } if words == ["T.1", "Stop"]
    ));
}

#[test]
fn parses_the_storage_probe_command() {
    let probe = Cli::try_parse_from([
        "ignite",
        "internal",
        "probe-storage",
        "/h/monitor/storage-E__trees.lock",
        "E:\\trees",
    ])
    .unwrap();
    assert!(matches!(
        probe.command,
        Command::Internal {
            command: InternalCommand::ProbeStorage { lock, root }
        } if lock == std::path::Path::new("/h/monitor/storage-E__trees.lock")
            && root == std::path::Path::new("E:\\trees")
    ));
}

/// `ignite rush [end]` reaches the daemon's `rush` verb, and the verb is left out of `--help`:
/// only the operator's `/rush` skill names it.
#[test]
fn rush_reaches_the_daemon_and_is_hidden_from_help() {
    for (raw, args) in [
        (vec!["ignite", "rush"], Vec::<&str>::new()),
        (vec!["ignite", "rush", "end"], vec!["end"]),
    ] {
        let raw: Vec<String> = raw.into_iter().map(str::to_owned).collect();
        let cli = Cli::try_parse_from(&raw).unwrap();
        assert!(matches!(cli.command, Command::Rush { .. }));
        let request = crate::client::request(cli.command.verb(), &raw, PathBuf::default(), None);
        assert_eq!(request.verb, "rush");
        assert_eq!(request.args, args);
    }
    let help = <Cli as clap::CommandFactory>::command()
        .render_help()
        .to_string();
    assert!(!help.contains("rush"), "{help}");
}

#[test]
fn fleet_cloud_launches_one_ticket_or_edits_the_policy_but_not_both() {
    use crate::fleet::{CloudCommand, FleetCommand};
    let cli = Cli::try_parse_from(["ignite", "fleet", "cloud", "launch", "EEG6J.4"]).unwrap();
    let Command::Fleet {
        command:
            Some(FleetCommand::Cloud {
                command: Some(CloudCommand::Launch { ticket, provider }),
                on: false,
                off: false,
                max_sessions: None,
                codex_sessions: None,
            }),
    } = cli.command
    else {
        panic!("not fleet cloud launch: {:?}", cli.command);
    };
    assert_eq!(ticket, "EEG6J.4");
    assert_eq!(provider, crate::fleet::Provider::Claude);
    let cli = Cli::try_parse_from([
        "ignite",
        "fleet",
        "cloud",
        "launch",
        "EEG6J.4",
        "--provider",
        "codex",
    ])
    .unwrap();
    assert!(matches!(
        cli.command,
        Command::Fleet {
            command: Some(FleetCommand::Cloud {
                command: Some(CloudCommand::Launch {
                    provider: crate::fleet::Provider::Codex,
                    ..
                }),
                ..
            }),
        }
    ));
    let cli = Cli::try_parse_from(["ignite", "fleet", "cloud", "--on"]).unwrap();
    assert!(matches!(
        cli.command,
        Command::Fleet {
            command: Some(FleetCommand::Cloud {
                command: None,
                on: true,
                ..
            })
        }
    ));
    let cli = Cli::try_parse_from(["ignite", "fleet", "cloud", "--codex-sessions", "2"]).unwrap();
    assert!(matches!(
        cli.command,
        Command::Fleet {
            command: Some(FleetCommand::Cloud {
                command: None,
                codex_sessions: Some(2),
                ..
            })
        }
    ));
    assert!(
        Cli::try_parse_from(["ignite", "fleet", "cloud", "--on", "launch", "EEG6J.4"]).is_err()
    );
    assert!(Cli::try_parse_from(["ignite", "fleet", "cloud", "launch"]).is_err());
}

#[test]
fn fleet_pool_takes_a_general_weight() {
    use crate::fleet::FleetCommand;
    let cli = Cli::try_parse_from(["ignite", "fleet", "pool", "--general", "400"]).unwrap();
    assert!(matches!(
        cli.command,
        Command::Fleet {
            command: Some(FleetCommand::Pool {
                general: Some(400),
                ..
            })
        }
    ));
}

#[test]
fn fleet_pool_takes_repeated_source_allocations() {
    use crate::fleet::FleetCommand;
    let cli = Cli::try_parse_from([
        "ignite",
        "fleet",
        "pool",
        "--source",
        "bug_reports=1000",
        "--source",
        "flaky=default",
    ])
    .unwrap();
    let Command::Fleet {
        command: Some(FleetCommand::Pool { general, source }),
    } = cli.command
    else {
        panic!("not fleet pool");
    };
    assert_eq!(general, None);
    assert_eq!(source, ["bug_reports=1000", "flaky=default"]);
}

#[test]
fn fleet_freeze_switches_on_or_off_but_not_both() {
    use crate::fleet::FleetCommand;
    let off = Cli::try_parse_from(["ignite", "fleet", "freeze", "--off"]).unwrap();
    assert!(matches!(
        off.command,
        Command::Fleet {
            command: Some(FleetCommand::Freeze {
                on: false,
                off: true
            })
        }
    ));
    let on = Cli::try_parse_from(["ignite", "fleet", "freeze", "--on"]).unwrap();
    assert!(matches!(
        on.command,
        Command::Fleet {
            command: Some(FleetCommand::Freeze {
                on: true,
                off: false
            })
        }
    ));
    assert!(Cli::try_parse_from(["ignite", "fleet", "freeze", "--on", "--off"]).is_err());
}
