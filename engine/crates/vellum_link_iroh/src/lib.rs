//! The blocking multiplayer frame link over a single iroh QUIC stream.

#[cfg(target_os = "ios")]
extern crate iroh_ios as iroh;

mod identity;
mod invite;
mod transport;

pub use identity::Identity;
pub use invite::RemoteInvite;
pub use transport::IrohLink;

use std::{
    future::Future,
    net::Ipv4Addr,
    sync::{Arc, Mutex, PoisonError, Weak},
    time::Duration,
};

use iroh::{
    Endpoint, RelayMode, Watcher,
    endpoint::{NetReportConfig, PortmapperConfig, presets},
};
use tokio::runtime::{Builder, Handle, Runtime};
use vellum_link::{Invite, LinkError};
use vellum_net::Limits;

use crate::invite::{Address, relay_url};

const ALPN: &[u8] = b"vellum/table/1";
const RUNTIME_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(1);

/// The Tokio runtime shared by all live `IrohHost` and `IrohLink` handles.
///
/// The last handle to drop shuts the runtime down within `RUNTIME_SHUTDOWN_TIMEOUT`, so no
/// `vellum-iroh` worker threads remain after the client closes, and a later client in the same
/// process acquires a fresh runtime.
pub(crate) struct OwnedRuntime(Option<Runtime>);

impl OwnedRuntime {
    pub(crate) fn acquire() -> Result<Arc<Self>, LinkError> {
        static SHARED: Mutex<Weak<OwnedRuntime>> = Mutex::new(Weak::new());
        let mut shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(existing) = shared.upgrade() {
            return Ok(existing);
        }
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("vellum-iroh")
            .enable_all()
            .build()
            .map_err(io_error)?;
        let owned = Arc::new(Self(Some(runtime)));
        *shared = Arc::downgrade(&owned);
        Ok(owned)
    }

    pub(crate) fn runtime(&self) -> &Runtime {
        self.0
            .as_ref()
            .expect("owned iroh runtime is present until drop")
    }
}

impl Drop for OwnedRuntime {
    fn drop(&mut self) {
        if let Some(runtime) = self.0.take() {
            if Handle::try_current().is_ok() {
                std::thread::scope(|scope| {
                    let _ = scope
                        .spawn(|| runtime.shutdown_timeout(RUNTIME_SHUTDOWN_TIMEOUT))
                        .join();
                });
            } else {
                runtime.shutdown_timeout(RUNTIME_SHUTDOWN_TIMEOUT);
            }
        }
    }
}

#[derive(Clone, Default)]
pub enum RelayChoice {
    #[default]
    Default,
    Url(String),
    /// The custom relay at this URL, with the endpoint bound only on IPv4 loopback and port
    /// mapping and network reports off, as for `Disabled`. A test points it at a relay on
    /// loopback, so that the endpoint sends nothing beyond the machine.
    LoopbackUrl(String),
    /// Bind only on IPv4 loopback and disable all Internet discovery.
    Disabled,
}

#[derive(Clone)]
pub struct IrohHost {
    endpoint: Endpoint,
    runtime: Arc<OwnedRuntime>,
    limits: Limits,
}

impl IrohHost {
    /// Open a table endpoint within the table relay's registered limits.
    pub fn open(identity: Identity, relay: RelayChoice) -> Result<(Self, Invite), LinkError> {
        Self::open_within(identity, relay, Limits::TABLE_RELAY)
    }

    /// Open a table endpoint that waits on the network at most as long as `limits` says.
    pub fn open_within(
        identity: Identity,
        relay: RelayChoice,
        limits: Limits,
    ) -> Result<(Self, Invite), LinkError> {
        let runtime = OwnedRuntime::acquire()?;
        let host_runtime = Arc::clone(&runtime);
        wait_within(&runtime, limits, async move {
            let offline = matches!(relay, RelayChoice::Disabled);
            let endpoint = bind(identity, relay, 0).await?;
            let address = if offline {
                let port = endpoint
                    .bound_sockets()
                    .first()
                    .ok_or(LinkError::Closed)?
                    .port();
                Address::Loopback(port)
            } else {
                wait_for_relay(&endpoint, limits).await?;
                let status = endpoint.home_relay_status().get();
                let relay = status
                    .iter()
                    .find(|relay| relay.is_connected())
                    .ok_or_else(|| LinkError::Io("Vellum lost its relay connection.".into()))?;
                Address::Relay(relay.url().clone())
            };
            let invite = RemoteInvite::new(endpoint.id(), address)?.encode();
            Ok((
                Self {
                    endpoint,
                    runtime: host_runtime,
                    limits,
                },
                invite,
            ))
        })
    }

    /// Restore the endpoint at the address in its saved invite, within the table relay's
    /// registered limits.
    pub fn resume(identity: Identity, invite: &Invite) -> Result<Self, LinkError> {
        Self::resume_within(identity, invite, Limits::TABLE_RELAY)
    }

    /// Restore the endpoint at the address in its saved invite, waiting on the network at most
    /// as long as `limits` says.
    pub fn resume_within(
        identity: Identity,
        invite: &Invite,
        limits: Limits,
    ) -> Result<Self, LinkError> {
        let invite = RemoteInvite::decode(invite)?;
        if invite.endpoint_id() != identity.endpoint_id() {
            return Err(LinkError::Refused(
                "The saved invite belongs to a different Vellum identity.".into(),
            ));
        }
        let (relay, port) = match invite.address() {
            Address::Relay(url) => (RelayChoice::Url(url.to_string()), 0),
            Address::Loopback(port) => (RelayChoice::Disabled, *port),
        };
        let runtime = OwnedRuntime::acquire()?;
        let host_runtime = Arc::clone(&runtime);
        wait_within(&runtime, limits, async move {
            let online = !matches!(relay, RelayChoice::Disabled);
            let endpoint = bind(identity, relay, port).await?;
            if online {
                wait_for_relay(&endpoint, limits).await?;
            }
            Ok(Self {
                endpoint,
                runtime: host_runtime,
                limits,
            })
        })
    }

    /// Stop accepting and release the endpoint, including its bound socket.
    pub fn close(self) -> Result<(), LinkError> {
        wait(&self.runtime, async {
            self.endpoint.close().await;
            Ok(())
        })
    }

    /// Accept one connection. A client must open its table stream within the read limit.
    pub fn accept(&self) -> Result<IrohLink, LinkError> {
        wait(&self.runtime, async {
            let incoming = self.endpoint.accept().await.ok_or(LinkError::Closed)?;
            tokio::time::timeout(self.limits.read, async {
                let connection = incoming.await.map_err(io_error)?;
                let (send, receive) = connection.accept_bi().await.map_err(io_error)?;
                // Read the stream marker, which makes open_bi visible before Hello.
                IrohLink::accept_stream(
                    Arc::clone(&self.runtime),
                    self.endpoint.clone(),
                    connection,
                    send,
                    receive,
                )
                .await
            })
            .await
            .map_err(|_| LinkError::Refused("The guest did not open a Vellum stream.".into()))?
        })
    }
}

async fn wait_for_relay(endpoint: &Endpoint, limits: Limits) -> Result<(), LinkError> {
    tokio::time::timeout(limits.connect, endpoint.online())
        .await
        .map_err(|_| LinkError::Io("Vellum could not reach its relay.".into()))
}

async fn bind(
    identity: Identity,
    relay: RelayChoice,
    local_port: u16,
) -> Result<Endpoint, LinkError> {
    // Minimal supplies TLS without publishing endpoint addresses to a DNS service.
    let builder = Endpoint::builder(presets::Minimal)
        .secret_key(identity.0)
        .alpns(vec![ALPN.to_vec()]);
    let custom = |url: &str| {
        relay_url(url)
            .map(|url| RelayMode::custom([url]))
            .ok_or_else(|| LinkError::Refused("The Vellum relay URL is invalid.".into()))
    };
    let builder = match relay {
        RelayChoice::Default => builder.relay_mode(RelayMode::Default),
        RelayChoice::Url(url) => builder.relay_mode(custom(&url)?),
        RelayChoice::LoopbackUrl(url) => local_only(builder.relay_mode(custom(&url)?), local_port)?,
        RelayChoice::Disabled => local_only(builder.relay_mode(RelayMode::Disabled), local_port)?,
    };
    builder.bind().await.map_err(io_error)
}

/// `builder` bound only on IPv4 loopback at `local_port`, with no port mapping and the smallest
/// network report, so that the endpoint opens no socket a remote host could reach.
fn local_only(
    builder: iroh::endpoint::Builder,
    local_port: u16,
) -> Result<iroh::endpoint::Builder, LinkError> {
    builder
        .portmapper_config(PortmapperConfig::Disabled)
        .net_report_config(NetReportConfig::minimal())
        .clear_ip_transports()
        .bind_addr((Ipv4Addr::LOCALHOST, local_port))
        .map_err(io_error)
}

fn wait<T: Send>(
    runtime: &OwnedRuntime,
    future: impl Future<Output = Result<T, LinkError>> + Send,
) -> Result<T, LinkError> {
    let runtime = runtime.runtime();
    if Handle::try_current().is_ok() {
        // The app may call us from Tauri's Tokio runtime. Tokio does not let
        // that thread enter a second runtime while it is already driving a task.
        std::thread::scope(|scope| {
            scope
                .spawn(|| runtime.block_on(future))
                .join()
                .map_err(|_| LinkError::Closed)
        })?
    } else {
        runtime.block_on(future)
    }
}

/// [`wait`] for `future`, giving up once it has taken longer than `limits.total`.
fn wait_within<T: Send>(
    runtime: &OwnedRuntime,
    limits: Limits,
    future: impl Future<Output = Result<T, LinkError>> + Send,
) -> Result<T, LinkError> {
    wait(runtime, async move {
        tokio::time::timeout(limits.total, future)
            .await
            .map_err(|_| LinkError::Io("Vellum's connection took too long.".into()))?
    })
}

fn io_error(error: impl std::fmt::Display) -> LinkError {
    LinkError::Io(error.to_string())
}
