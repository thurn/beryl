//! The `ignite` commands that only a fleet machine can run, because they read or change the
//! hub's private data, which a cloud session's token does not reach. The cloud listener serves a
//! cloud session only the routes in [`crate::protocol::cloud::CLOUD_ROUTES`]: reading any
//! ticket, commenting, filing tickets and updating its own ticket's notes, estimates and
//! labels, and handing back or closing its own ticket.
//!
//! Two parts of Ignite read [`HUB_COMMANDS`]. In a cloud session the `ignite` executable
//! refuses a command the table marks [`Refusal::Whole`] before it sends anything, and says to
//! release the ticket with `--needs` [`HUB_CAPABILITY`]. Dispatch treats a ticket whose text
//! names any command in the table as needing [`HUB_CAPABILITY`], which the cloud never offers.
//!
//! Seen in the week to Dec 11, 2026: 10 of the 23 cloud sessions that released their ticket with
//! a `needs:` label did so because the work named one of these commands, such as a scheduled
//! vizier round that reads `ignite ledger` and `ignite fleet`, or a cleanup that closes other
//! tickets with `ignite ticket close`. Each held a cloud slot for 20 to 60 minutes before a fleet
//! machine took it over.

/// The capability a ticket that names a hub command needs: the hub's private data and the fleet
/// commands, which every fleet machine offers and the cloud does not.
pub const HUB_CAPABILITY: &str = "fleet";

/// How much of a command a cloud session is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Every use: the command reads or writes only the hub's private routes.
    Whole,
    /// Most uses, but not all: `ignite ticket update` of the session's own notes, estimates and
    /// labels, or an `ignite ticket batch` that only files tickets, goes through the cloud
    /// listener. So the `ignite` executable leaves the hub to refuse the rest, while dispatch
    /// still keeps a ticket that names the command off the cloud: a ticket's text names such a
    /// command almost always to change other tickets.
    Partly,
}

/// One command: its words after `ignite`, and how much of it the cloud refuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HubCommand {
    pub words: &'static [&'static str],
    pub refusal: Refusal,
}

impl HubCommand {
    /// The command as it is typed, such as `ignite ticket close`.
    pub fn text(&self) -> String {
        format!("ignite {}", self.words.join(" "))
    }
}

const fn whole(words: &'static [&'static str]) -> HubCommand {
    HubCommand {
        words,
        refusal: Refusal::Whole,
    }
}

const fn partly(words: &'static [&'static str]) -> HubCommand {
    HubCommand {
        words,
        refusal: Refusal::Partly,
    }
}

/// Every command a cloud session is refused, wholly or in part. `ignite close` and
/// `ignite release` of the session's own ticket, `ignite ticket show`, `comment`, `create` and
/// `attachment`, and `ignite tell` all work in a cloud session, so none is here.
pub const HUB_COMMANDS: &[HubCommand] = &[
    whole(&["ledger"]),
    whole(&["fleet"]),
    whole(&["status"]),
    whole(&["flaky"]),
    whole(&["list"]),
    whole(&["ticket", "list"]),
    whole(&["ticket", "close"]),
    whole(&["ticket", "dep"]),
    partly(&["ticket", "update"]),
    partly(&["ticket", "batch"]),
];

/// The command in [`HUB_COMMANDS`] that `args` (the words after the program name, global
/// flags such as `--json` included) runs and that a cloud session is refused whole, if any.
pub fn refused_whole<S: AsRef<str>>(args: &[S]) -> Option<&'static HubCommand> {
    let words: Vec<&str> = args
        .iter()
        .map(AsRef::as_ref)
        .skip_while(|arg| arg.starts_with('-'))
        .collect();
    HUB_COMMANDS
        .iter()
        .find(|command| command.refusal == Refusal::Whole && words.starts_with(command.words))
}

/// The first command in [`HUB_COMMANDS`] that `text` names in a code span, such as
/// `` `ignite ledger --hours 24` `` or `` `ignite ticket close X` ``, or on a line that starts
/// with it, as in a fenced block. Prose that only mentions a command's name (the ledger, the
/// fleet view) names none.
pub fn named_in(text: &str) -> Option<&'static HubCommand> {
    let spans = text
        .split('`')
        .skip(1)
        .step_by(2)
        .chain(text.lines().map(str::trim_start));
    for span in spans {
        let mut words = span.split_whitespace();
        if words.next() != Some("ignite") {
            continue;
        }
        let rest: Vec<&str> = words.collect();
        if let Some(command) = HUB_COMMANDS
            .iter()
            .find(|command| rest.starts_with(command.words))
        {
            return Some(command);
        }
    }
    None
}

#[cfg(test)]
#[path = "hub_commands_tests.rs"]
mod tests;
