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
//! let client = Mine::new(address, vellum_net::Limits::MINE);
//! ```
//!

use std::time::Duration;

/// Reports whether this Windows process is running under Wine.
///
/// A test may skip a Windows API call Wine does not implement. Print the missing Wine feature
/// when skipping and keep testing Vellum's own logic.
#[cfg(windows)]
#[must_use]
#[allow(unsafe_code)]
pub fn under_wine() -> bool {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

    let ntdll: Vec<u16> = "ntdll.dll\0".encode_utf16().collect();
    // SAFETY: ntdll is loaded for the lifetime of the process. Both names are terminated and
    // the function pointer is only checked for presence.
    unsafe {
        let module = GetModuleHandleW(ntdll.as_ptr());
        !module.is_null() && GetProcAddress(module, c"wine_get_version".as_ptr().cast()).is_some()
    }
}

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

    /// The card image downloader (`vellum_art`). Its read limit is one second because dropping
    /// the image cache waits for a download under way, which notices the drop only between two
    /// reads. A stalled download fails and is tried again.
    pub const IMAGES: Self = Self::new(5, 1, 30);

    /// The table relay of online play (`vellum_link_iroh`). `connect` bounds reaching the relay
    /// and dialing the host. `read` bounds how long the host waits for an accepted guest to
    /// open its table stream. `total` bounds opening the endpoint and connecting, together.
    pub const TABLE_RELAY: Self = Self::new(15, 15, 30);

    /// The updater (`vellum_update`). `total` bounds only the wait for a response's headers, not
    /// reading its body: a new version's files take minutes to download, and `read` already ends
    /// a body that stalls. `read` is one second because closing the app joins the updater
    /// thread, which sees its stop flag only between reads. A cut-off download resumes where it
    /// stopped.
    pub const UPDATES: Self = Self::new(5, 1, 30);

    /// The telemetry uploader (`vellum_telemetry`). `total` bounds one whole request, connection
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

    #[cfg(windows)]
    #[test]
    fn detects_wine_when_launched_with_the_ignite_prefix() {
        assert_eq!(under_wine(), std::env::var_os("WINEPREFIX").is_some());
    }

    #[cfg(windows)]
    #[test]
    fn unix_stream_sockets_exchange_a_message() {
        use std::io::{Read, Write};

        use socket2::{Domain, SockAddr, Socket, Type};

        let directory = tempfile::tempdir().expect("a temporary folder for the socket");
        let address = SockAddr::unix(directory.path().join("sock")).expect("a Winsock path");
        let listener = Socket::new(Domain::UNIX, Type::STREAM, None).expect("an AF_UNIX listener");
        listener.bind(&address).expect("the AF_UNIX socket binds");
        listener.listen(1).expect("the socket listens");

        let mut client = Socket::new(Domain::UNIX, Type::STREAM, None).expect("an AF_UNIX client");
        client.connect(&address).expect("the client connects");
        let (mut server, _) = listener.accept().expect("the listener accepts");
        server
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("the server read timeout is set");
        client.write_all(b"Vellum").expect("the client sends");
        let mut received = [0; 5];
        server.read_exact(&mut received).expect("the server reads");
        assert_eq!(&received, b"Vellum");
    }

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
