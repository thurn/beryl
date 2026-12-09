//! Host-side handshake and dispatch into a table that owns the game state.

use std::time::Duration;

/// Shared by local callers and the link loop so requests wait in FIFO order.
pub use parking_lot::FairMutex as TableQueue;

use serde_json::Value;

use crate::{
    Link, LinkError, PeerInfo,
    connection::{Connection, HANDSHAKE_TIMEOUT, Heartbeat, Outbox},
    handshake::{Side, Trace},
    wire::{Message, RefusalReason, TableStatus, VERSION_MISMATCH},
};

pub trait Hosted {
    fn seat_for(&mut self, name: &str) -> Option<u8>;

    /// Apply the action and send both seats their updates before returning.
    /// A refused action emits no updates.
    /// Local actions should hold the same table queue for the same sequence of work.
    fn act(&mut self, seat: u8, action: Value) -> Result<(), RefusalReason>;

    /// Prepare the first seat snapshot before admitting the connection.
    fn update_for(&mut self, seat: u8, peer: &PeerInfo) -> Result<Value, LinkError>;
    fn lobby_for(&mut self, seat: u8) -> Option<Value>;

    /// Install the sender for subsequent actions. The initial snapshot is
    /// already queued when this runs.
    fn connected(&mut self, _seat: u8, _sender: Sender) {}

    /// Report a wire mismatch to the local player after authenticating the invite.
    fn version_mismatch(&mut self, _reason: &str) {}

    fn left(&mut self, seat: u8);
    fn dropped(&mut self, seat: u8);
}

/// The host's handshake state. Reuse it for consecutive links to one table.
pub struct Host {
    wire: String,
    secret: String,
    name: String,
    guest: Option<(String, u8)>,
}

impl Host {
    pub fn new(
        wire: impl Into<String>,
        secret: impl Into<String>,
        name: impl Into<String>,
    ) -> Self {
        Self {
            wire: wire.into(),
            secret: secret.into(),
            name: name.into(),
            guest: None,
        }
    }

    /// Restore the guest's reservation when reopening a saved table.
    pub fn restore_guest(&mut self, name: impl Into<String>, seat: u8) {
        self.guest = Some((name.into(), seat));
    }
}

#[derive(Clone)]
pub struct Sender(Outbox);

impl Sender {
    pub fn update(&self, payload: Value) -> Result<(), LinkError> {
        self.0.send(&Message::Update(payload))
    }

    pub fn lobby(&self, payload: Value) -> Result<(), LinkError> {
        self.0.send(&Message::Lobby(payload))
    }

    pub fn leave(&self) -> Result<(), LinkError> {
        self.0.finish(&Message::Leave)
    }

    /// Interrupt the link so a guest can reconnect.
    pub fn disconnect(&self) {
        self.0.close();
    }

    pub fn peer(&self) -> PeerInfo {
        self.0.peer()
    }
}

/// Serve one accepted link. The caller can accept another after this returns.
pub fn serve(
    link: impl Link + 'static,
    host: &mut Host,
    hosted: &TableQueue<impl Hosted>,
    ping_interval: Duration,
) -> Result<(), LinkError> {
    serve_traced(link, host, hosted, ping_interval, &Trace::new(Side::Host))
}

fn serve_traced(
    link: impl Link + 'static,
    host: &mut Host,
    hosted: &TableQueue<impl Hosted>,
    ping_interval: Duration,
    trace: &Trace,
) -> Result<(), LinkError> {
    let connection = trace.check("open link", Connection::new(link))?;
    trace.progress("Link opened. Waiting for Hello.");
    let Message::Hello(hello) = connection.handshake(HANDSHAKE_TIMEOUT, trace, "receive Hello")?
    else {
        trace.failed("receive Hello", "unexpected message");
        return Err(LinkError::Refused(
            "The guest must send hello first.".into(),
        ));
    };
    if hello.secret != host.secret {
        trace.failed("authenticate Hello", "refused");
        return Err(LinkError::Refused("The invite secret is incorrect.".into()));
    }
    if hello.wire != host.wire {
        trace.failed("check wire version", "version mismatch");
        let reason = VERSION_MISMATCH.to_owned();
        hosted.lock().version_mismatch(&reason);
        let _ = connection.outbox.finish(&Message::Mismatch {
            reason: reason.clone(),
        });
        return Err(LinkError::Refused(reason));
    }
    connection.set_name(hello.name.clone());

    trace.progress("Hello accepted. Waiting for table access.");
    let seat;
    {
        let mut table = hosted.lock();
        trace.progress("Table locked. Checking guest admission.");
        let status;
        (seat, status) = trace.check(
            "admit guest",
            match &host.guest {
                Some((name, seat)) if name == &hello.name => Ok((*seat, TableStatus::Resumed)),
                Some(_) => Err(LinkError::Refused("The guest seat is reserved.".into())),
                None => {
                    trace.progress("No guest seat is reserved. Reserving a seat.");
                    table
                        .seat_for(&hello.name)
                        .map(|seat| (seat, TableStatus::New))
                        .ok_or_else(|| {
                            LinkError::Refused("There is no guest seat available.".into())
                        })
                }
            },
        )?;
        let mut initial = || {
            let sender = Sender(connection.outbox.clone());
            trace.progress("Guest admitted. Preparing initial view.");
            let update = trace.check(
                "prepare initial view",
                table.update_for(seat, &sender.peer()),
            )?;
            trace.progress("Initial view prepared. Queueing Welcome.");
            connection.outbox.queue_welcome(
                &Message::Welcome {
                    seat,
                    table: status,
                    host: host.name.clone(),
                },
                trace,
            )?;
            trace.check("queue initial view", sender.update(update))?;
            if let Some(lobby) = table.lobby_for(seat) {
                trace.check("queue initial lobby", sender.lobby(lobby))?;
            }
            table.connected(seat, sender);
            Ok(())
        };
        host.guest = Some((hello.name, seat));
        if let Err(error) = initial() {
            table.dropped(seat);
            return Err(error);
        }
    }

    let result = serve_actions(&connection, hosted, seat, ping_interval);
    let mut table = hosted.lock();
    if result.is_ok() || connection.outbox.is_finishing() {
        table.left(seat);
        host.guest = None;
        Ok(())
    } else {
        table.dropped(seat);
        result
    }
}

fn serve_actions(
    connection: &Connection,
    hosted: &TableQueue<impl Hosted>,
    seat: u8,
    ping_interval: Duration,
) -> Result<(), LinkError> {
    let mut heartbeat = Heartbeat::new(ping_interval);
    loop {
        match connection.receive(&mut heartbeat)? {
            Message::Act { n, action } => {
                let mut table = hosted.lock();
                if connection.outbox.is_finishing() {
                    return Ok(());
                }
                let reply = match table.act(seat, action) {
                    Ok(()) => Message::Done { n },
                    Err(reason) => Message::Refused { n, reason },
                };
                connection.outbox.send(&reply)?;
            }
            Message::Leave => return Ok(()),
            _ => {
                return Err(LinkError::Refused(
                    "Unexpected message from the guest.".into(),
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        memory,
        wire::{Hello, encode},
    };

    struct UnavailableView {
        dropped: bool,
    }

    impl Hosted for UnavailableView {
        fn seat_for(&mut self, _: &str) -> Option<u8> {
            Some(1)
        }

        fn act(&mut self, _: u8, _: Value) -> Result<(), RefusalReason> {
            unreachable!("the guest never received Welcome")
        }

        fn update_for(&mut self, _: u8, _: &PeerInfo) -> Result<Value, LinkError> {
            Err(LinkError::Io("private save path".into()))
        }

        fn lobby_for(&mut self, _: u8) -> Option<Value> {
            unreachable!("the guest never received Welcome")
        }

        fn left(&mut self, _: u8) {
            unreachable!("the guest never received Welcome")
        }

        fn dropped(&mut self, seat: u8) {
            assert_eq!(seat, 1);
            self.dropped = true;
        }
    }

    #[test]
    fn a_failed_initial_view_reports_that_guest_admission_completed() {
        let (link, mut peer) = memory::pair();
        let mut host = Host::new("version", "invite secret", "host name");
        peer.send(&encode(&Message::Hello(Hello {
            wire: "version".into(),
            secret: "invite secret".into(),
            name: "guest name".into(),
        })))
        .unwrap();
        let table = TableQueue::new(UnavailableView { dropped: false });
        let (trace, diagnostics) = Trace::capture(Side::Host);

        assert_eq!(
            serve_traced(link, &mut host, &table, Duration::ZERO, &trace),
            Err(LinkError::Io("private save path".into()))
        );
        assert_eq!(peer.receive(), Err(LinkError::Closed));
        assert!(table.into_inner().dropped);
        let prefix = diagnostics.try_recv().unwrap();
        let (prefix, first) = prefix.split_once(": ").unwrap();
        assert!(prefix.starts_with("table handshake host #"));
        assert_eq!(first, "Link opened. Waiting for Hello.");
        let remaining: Vec<_> = diagnostics.try_iter().collect();
        assert_eq!(
            remaining,
            [
                "Hello accepted. Waiting for table access.",
                "Table locked. Checking guest admission.",
                "No guest seat is reserved. Reserving a seat.",
                "Guest admitted. Preparing initial view.",
                "prepare initial view failed (I/O error)",
            ]
            .map(|step| format!("{prefix}: {step}"))
        );
    }
}
