//! `ignite pool`'s subcommands, which the daemon's `pool` verb answers.

use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum PoolCommand {
    /// List the pool's sessions and what each holds.
    List,
    /// Stop handing off new tickets; running workers finish.
    Pause {
        /// On every machine.
        #[arg(long)]
        all: bool,
        /// With `--all`: still hand off the tickets that hold master back (regressions and
        /// justiciar tickets), one at a time per machine.
        #[arg(long, requires = "all")]
        except_holding_master: bool,
    },
    /// Start handing off tickets again. An emergency in force goes on; `ignite emergency end`
    /// ends it.
    Resume {
        /// On every machine.
        #[arg(long)]
        all: bool,
    },
    /// Print the newest sample of each Claude plan window, and the usage hold if one is in
    /// force.
    Usage,
    /// Take back the newest build tickets of a machine that holds more than its limit, without
    /// the workers' help: their work is saved and the tickets are open again. For the operator,
    /// incident commanders and justiciars.
    Shed {
        /// The machine to shed on, by name; this machine when left out.
        #[arg(long)]
        machine: Option<String>,
        /// The number of build tickets to keep; the machine's limit when left out.
        #[arg(long)]
        to: Option<u32>,
    },
    /// End one worker on whichever machine runs it, without its help: its turn and its commands
    /// stop, its work is saved and its ticket is open again, with the reason as the release
    /// comment. For the operator, incident commanders and justiciars, and for a person's session
    /// (desktop or terminal, never a worker) when the person asks for the stop.
    Stop {
        /// The ticket the worker holds, or its session.
        target: String,
        /// Why it is stopped, recorded on the ticket.
        #[arg(short = 'm', long = "message")]
        reason: String,
        /// Release the tree without saving its work.
        #[arg(long)]
        discard: bool,
        /// Also set the ticket's allocation to zero, so the pool does not hand it straight back
        /// out.
        #[arg(long)]
        park: bool,
    },
    /// Print the digest of a CLI worker's transcript (what it said, its tool calls and how each
    /// turn ended) and follow it until interrupted.
    Watch {
        /// The ticket the worker holds or last held, or its session.
        target: String,
        /// Print what exists and exit.
        #[arg(long)]
        no_follow: bool,
    },
}
