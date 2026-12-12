//! The `ignite` commands a cloud session cannot run, because they read or change what only the
//! hub's private listener serves: fleet state, records, flaky-check state, other tickets.
//!
//! A cloud session's container reaches the hub only through the cloud listener, whose routes
//! read one ticket and its attachments, file tickets, update the session's own ticket and
//! comment ([`crate::protocol::cloud`]), and its daemon serves only the verbs a session works
//! its ticket with (`ignite_daemon::main::cloud`). The commands in [`REFUSED`] need more than
//! that. Two places read this table:
//!
//! - `ignite` in a cloud session refuses each of them before it starts, and says to release the
//!   ticket with `--needs` [`HUB_CAPABILITY`].
//! - Dispatch gives a ticket whose body or acceptance names one of them the need
//!   [`HUB_CAPABILITY`] ([`crate::needs::NeedSource::Command`]), which the cloud does not offer,
//!   so the cloud is not handed work it would only release. Of the 23 cloud releases that added a
//!   `needs:` label in the week to 2026-12-11, 10 were tickets whose work used such a command,
//!   such as a scheduled round's copy that told the worker to read `ignite ledger` and rewrite
//!   the meta-ticket's notes with `ignite ticket update <meta-ticket>`.
//!
//! A ticket that only mentions a command, such as a change to what `ignite status` prints, is
//! kept off the cloud too: text cannot tell running a command from describing it. In that same
//! week 13 of the 130 tickets the cloud finished named one, and a fleet machine works those.

use crate::ids::TicketId;

/// The capability a ticket that names a refused command needs: fleet machines offer it and the
/// cloud does not.
pub const HUB_CAPABILITY: &str = "fleet";

/// Which uses of a command a cloud session is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    /// Every use.
    Always,
    /// A use whose first argument is a ticket other than the session's own, as with `ignite
    /// ticket update`, which the cloud listener applies to the session's own ticket alone.
    OtherTicket,
}

/// The words after `ignite` of each command a cloud session is refused, with when.
const REFUSED: &[(&[&str], Scope)] = &[
    // Read the hub's private API, which the cloud listener has no route for.
    (&["fleet"], Scope::Always),
    (&["ledger"], Scope::Always),
    (&["flaky"], Scope::Always),
    // Daemon verbs that a cloud session's daemon does not serve.
    (&["status"], Scope::Always),
    (&["pool"], Scope::Always),
    // Ticket reads of more than one named ticket: the cloud listener reads one ticket by ID.
    (&["list"], Scope::Always),
    (&["ticket", "list"], Scope::Always),
    (&["ticket", "ready"], Scope::Always),
    (&["ticket", "children"], Scope::Always),
    (&["ticket", "search"], Scope::Always),
    (&["ticket", "graph"], Scope::Always),
    (&["ticket", "export"], Scope::Always),
    // Ticket writes other than filing, commenting and updating the session's own ticket. A
    // session closes its own ticket with `ignite close`, not `ignite ticket close`.
    (&["ticket", "close"], Scope::Always),
    (&["ticket", "reopen"], Scope::Always),
    (&["ticket", "defer"], Scope::Always),
    (&["ticket", "claim"], Scope::Always),
    (&["ticket", "dep", "add"], Scope::Always),
    (&["ticket", "dep", "remove"], Scope::Always),
    (&["ticket", "update"], Scope::OtherTicket),
];

/// The refused command that `args` (the words after `ignite`, global options such as `--json`
/// included) run in a cloud session working `own`, such as `ignite ticket update T2`, or `None`
/// when the session may run it.
pub fn refused(args: &[&str], own: &TicketId) -> Option<String> {
    let args: Vec<&str> = args
        .iter()
        .copied()
        .skip_while(|word| word.starts_with('-'))
        .collect();
    REFUSED.iter().find_map(|(words, scope)| {
        if !args.starts_with(words) {
            return None;
        }
        let command = format!("ignite {}", words.join(" "));
        match scope {
            Scope::Always => Some(command),
            Scope::OtherTicket => {
                let ticket = args.get(words.len()).copied().filter(|word| minted(word))?;
                (!ticket.eq_ignore_ascii_case(own.as_str())).then(|| format!("{command} {ticket}"))
            }
        }
    })
}

/// The first refused command that `text` names, as [`refused`] reads it, or `None`. A command
/// is `ignite` and the words after it, in or out of backquotes, so both `ignite fleet` and
/// `` `ignite ticket update MMGWN --notes-file x` `` count. `own` is the ticket the text
/// belongs to, which a cloud session may update.
pub fn named_in(text: &str, own: &TicketId) -> Option<String> {
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c == '`')
        .map(|word| word.trim_matches(|c: char| "\"'()[]<>,;:.*_!?".contains(c)))
        .filter(|word| !word.is_empty())
        .collect();
    words
        .iter()
        .enumerate()
        .filter(|(_, word)| **word == "ignite")
        .find_map(|(at, _)| refused(&words[at + 1..], own))
}

/// Whether `word` has the shape of an ID the hub mints, such as `MMGWN` or `EH9W5.1.17`, rather
/// than a placeholder such as `<id>` or a word of prose.
fn minted(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_uppercase())
        && word.len() >= 2
        && word.split('.').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        })
}

#[cfg(test)]
#[path = "cloud_refused_tests.rs"]
mod tests;
