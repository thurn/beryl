//! The time limits of every network client in the app, in one list.
//!
//! A client that waits without a limit on a host that does not answer hangs the app, and a test
//! cannot tell that hang from a slow host without waiting for it. So every client that opens a
//! connection takes its [`Limits`] from here, and is listed in [`CLIENTS`] under its name. A test
//! reads a client's limits with [`registered`] instead of waiting for them to pass, and passes a
//! client short limits and a closed port to see it give up.
//!
//! A new network client registers in three lines: a `Limits` constant on [`Limits`], an entry
//! in [`CLIENTS`], and a call that hands the constant to the client's constructor:
//!
//! ```text
//! pub const MINE: Limits = Limits::new(5, 10, 30);
//! Client { name: "mine", limits: Limits::MINE },
//! let client = Mine::new(address, beryl_net::Limits::MINE);
//! ```
//!

use std::time::Duration;

/// How long a client may wait on the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The longest opening a connection may take, from the first packet to a connection the
    /// client can use.
    pub connect: Duration,
    /// The longest one wait for data from an open connection may take.
    pub read: Duration,
    /// The longest one whole request or connection attempt may take.
    pub total: Duration,
}

impl Limits {
    /// Limits of `connect`, `read` and `total` seconds.
    #[must_use]
    pub const fn new(connect: u64, read: u64, total: u64) -> Self {
        Self {
            connect: Duration::from_secs(connect),
            read: Duration::from_secs(read),
            total: Duration::from_secs(total),
        }
    }

    /// The card image downloader (`beryl_art`). Its read limit is one second because dropping
    /// the image cache waits for a download under way, which notices the drop only between two
    /// reads. A stalled download fails and is tried again.
    pub const IMAGES: Self = Self::new(5, 1, 30);

    /// The table relay of online play (`beryl_link_iroh`). `connect` bounds reaching the relay
    /// and dialing the host. `read` bounds how long the host waits for an accepted guest to
    /// open its table stream. `total` bounds opening the endpoint and connecting, together.
    pub const TABLE_RELAY: Self = Self::new(15, 15, 30);

    /// The updater (`beryl_update`). `total` bounds only the wait for a response's headers, not
    /// reading its body: a new version's files take minutes to download, and `read` already ends
    /// a body that stalls. `read` is one second because closing the app joins the updater
    /// thread, which sees its stop flag only between reads. A cut-off download resumes where it
    /// stopped.
    pub const UPDATES: Self = Self::new(5, 1, 30);

    /// The telemetry uploader (`beryl_telemetry`). `total` bounds one whole request, connection
    /// to last byte, and stays under a minute because replays and bug reports run to a few
    /// megabytes.
    pub const TELEMETRY: Self = Self::new(5, 10, 59);
}

/// A network client of the app and the limits it uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Client {
    pub name: &'static str,
    pub limits: Limits,
}

/// Every network client in the app.
pub const CLIENTS: &[Client] = &[
    Client {
        name: "images",
        limits: Limits::IMAGES,
    },
    Client {
        name: "table-relay",
        limits: Limits::TABLE_RELAY,
    },
    Client {
        name: "updates",
        limits: Limits::UPDATES,
    },
    Client {
        name: "telemetry",
        limits: Limits::TELEMETRY,
    },
];

/// The limits of the client registered as `name`, or `None` when no client has that name.
#[must_use]
pub fn registered(name: &str) -> Option<Limits> {
    CLIENTS
        .iter()
        .find(|client| client.name == name)
        .map(|client| client.limits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_client_waits_a_bounded_time() {
        let most = Duration::from_secs(60);
        for client in CLIENTS {
            let Limits {
                connect,
                read,
                total,
            } = client.limits;
            for (what, limit) in [("connect", connect), ("read", read), ("total", total)] {
                assert!(
                    limit > Duration::ZERO && limit < most,
                    "{}'s {what} limit is {limit:?}",
                    client.name
                );
            }
        }
    }

    #[test]
    fn names_are_unique_and_found() {
        for client in CLIENTS {
            assert_eq!(registered(client.name), Some(client.limits));
            assert_eq!(
                CLIENTS.iter().filter(|c| c.name == client.name).count(),
                1,
                "{} is registered twice",
                client.name
            );
        }
        assert_eq!(registered("nothing"), None);
    }
}
