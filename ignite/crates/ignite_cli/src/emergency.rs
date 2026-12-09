//! The subcommands of `ignite emergency`, which the daemon's `emergency` verb answers (see
//! `ignite_daemon::emergency`).

use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum EmergencyCommand {
    /// Declare or renew an emergency for an incident or justiciar ticket you hold. By default,
    /// heavy verbs and worker hand-offs pause across the fleet for two hours. The declaring
    /// session, its ticket and tickets it allows can still run the paused verbs.
    Declare {
        ticket: String,
        /// Pause landings only. Workers can still claim tickets, build, and run checks.
        #[arg(long)]
        landings_only: bool,
    },
    /// Let one ticket's session run a heavy verb, or every heavy verb, during the emergency.
    Allow {
        ticket: String,
        /// `start`, `test`, `check`, `land`, `run`, `rebuild` or `audit`; every one if left out.
        verb: Option<String>,
    },
    /// Move the emergency in force onto an incident or justiciar ticket you hold, keeping what
    /// it pauses, its allowances and how it ends, such as a landings freeze that ends once
    /// master catches up.
    Adopt { ticket: String },
    /// End the emergency on every machine.
    End {
        /// The emergency's ticket, when it was declared on a ticket you do not hold.
        ticket: Option<String>,
    },
    /// List the latest changes to the emergency at the hub: each declaration, renewal,
    /// allowance, adoption and end, with its time and session.
    History,
    /// Lift the emergency on this machine alone when the declaring session is gone.
    Clear {
        /// Required: other machines go on enforcing it.
        #[arg(long, required = true)]
        local: bool,
        /// The ticket of the emergency to lift, when it was declared on a ticket you do not
        /// hold.
        #[arg(long)]
        emergency: Option<String>,
    },
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::EmergencyCommand;
    use crate::args::{Cli, Command};

    fn parse(line: &str) -> Command {
        Cli::try_parse_from(line.split_whitespace())
            .unwrap()
            .command
    }

    #[test]
    fn parses_each_emergency_command() {
        assert!(matches!(
            parse("ignite emergency"),
            Command::Emergency { command: None }
        ));
        assert!(matches!(
            parse("ignite emergency declare TJUS1"),
            Command::Emergency {
                command: Some(EmergencyCommand::Declare { ticket, landings_only: false })
            } if ticket == "TJUS1"
        ));
        assert!(matches!(
            parse("ignite emergency allow TWORK land"),
            Command::Emergency { command: Some(EmergencyCommand::Allow { verb: Some(v), .. }) } if v == "land"
        ));
        assert!(Cli::try_parse_from(["ignite", "emergency", "clear"]).is_err());
        assert!(matches!(
            parse("ignite emergency history"),
            Command::Emergency {
                command: Some(EmergencyCommand::History)
            }
        ));
        assert!(matches!(
            parse("ignite emergency adopt IINC1"),
            Command::Emergency { command: Some(EmergencyCommand::Adopt { ticket }) } if ticket == "IINC1"
        ));
        assert!(matches!(
            parse("ignite emergency end"),
            Command::Emergency {
                command: Some(EmergencyCommand::End { ticket: None })
            }
        ));
        assert!(
            matches!(parse("ignite wait emergency"), Command::Wait { handle } if handle == "emergency")
        );
    }
}
