//! The hub's HTTP server, on `tiny_http`, with one thread per request and a pool of database
//! connections that the threads share.
//!
//! Load is bounded: at most [`MAX_REQUEST_THREADS`] requests are answered at once (the next
//! gets 503), at most [`MAX_CONNECTIONS`] database connections are open (a request waits a few
//! seconds for one, then gets 503), and a request without a valid token may send only
//! [`MAX_UNAUTHENTICATED_BODY`] bytes.
//!
//! The private and public listeners have no socket timeouts, so a client that stalls mid-body
//! holds one of the request threads until it disconnects; the thread cap bounds the harm.
//! `tiny_http` 0.12 never hands out an accepted socket, and its `Listener` is a closed enum, so a
//! server cannot set `SO_RCVTIMEO` or `SO_SNDTIMEO` on each connection. Setting them on the
//! listening socket, which accepted sockets inherit, would also make an idle `accept` time out,
//! and `tiny_http`'s accept thread stops for good at its first error. The cloud listener, which
//! anyone on the internet can reach, is served behind a relay of its own that reads each request
//! with timeouts ([`gateway`]) and passes it to a `tiny_http` server on the loopback address.
//!
//! The server listens on the address it is given, normally the loopback address, and Tailscale
//! publishes it on the private network, as it did the ticket service. API requests live under
//! `/<project>/api`; other requests under `/<project>` are the dashboard's pages. The project is
//! the one in `ignite.toml`'s `[hub]`; any other answers 404 without touching the database.
//!
//! A route that panics answers 500 instead of dropping the connection.

use std::io::{self, Read};
use std::net::SocketAddr;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rusqlite::Connection;
use serde_json::json;
use tiny_http::{Header, Server};

use ignite_core::actions::Actions;
use ignite_core::config::{Config, PoolConfig, Rules};
use ignite_core::time::{SystemClock, Timestamp};
use ignite_core::traits::Clock;
use ignite_store::hub;

use crate::artifacts::ArtifactFiles;
use crate::attachments::AttachmentFiles;
use crate::auth;
use crate::dashboard;
use crate::routes::{self, Request, Response};
use crate::rules;

#[path = "server_cloud.rs"]
mod cloud;
#[path = "server_gateway.rs"]
pub mod gateway;

/// The largest request body the hub reads, which its clients check before sending.
const MAX_BODY: u64 = ignite_core::protocol::hub::MAX_BODY_BYTES;

/// The most requests answered at the same time, each on its own thread.
pub const MAX_REQUEST_THREADS: usize = 64;

/// The most requests the cloud listener answers at the same time, and the most connections its
/// relay holds open. Cloud sessions are few, and each sends one request at a time.
pub const MAX_CLOUD_THREADS: usize = 16;

/// The most database connections open at once. The long-poll waiters of `/feed` hold some of
/// them (`routes::feed::MAX_WAITERS`), so this stays well above that.
pub const MAX_CONNECTIONS: usize = 32;

/// How long a request waits for a free database connection before it gets 503.
const CONNECTION_WAIT: Duration = Duration::from_secs(5);

/// The shortest time between two attempts to evaluate the improvement rules.
const EVALUATION_RETRY: Duration = Duration::from_secs(600);

/// The largest body the hub reads from a request that carries no valid token, enough for a
/// machine's first registration.
pub const MAX_UNAUTHENTICATED_BODY: u64 = 64 * 1024;

/// The only API routes the public listener serves: those the dashboard's own script fetches on
/// a page without edit controls, and downloads of build artifacts. An entry ending in `/` is
/// every path under it. Every other API route answers 404 there, so a route added later stays
/// private until it is listed here. The dashboard's pages need no list: they answer only at the
/// addresses `dashboard::serve` knows, and each page leaves out what only the private listener
/// may show.
pub const PUBLIC_API: &[&str] = &["/feed", "/artifacts/"];

/// Whether the public listener serves the API route `api` (see [`PUBLIC_API`]).
fn public_api(api: &str) -> bool {
    PUBLIC_API.iter().any(|allowed| {
        allowed
            .strip_suffix('/')
            .map_or(api == *allowed, |_| api.starts_with(allowed))
    })
}

/// Which of the hub's listeners a server is. Each has its own request-thread cap and connection
/// pool, so a flood on one cannot starve another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listener {
    /// The private network's listener (`IGNITE_HUB_LISTEN`): every route, writes with a machine
    /// token or from the dashboard's edit controls, and the private data (transcripts,
    /// attachments, efficiency, the feed's details, edit controls).
    Private,
    /// The listener published beyond the private network (`IGNITE_HUB_PUBLIC_LISTEN`): only
    /// `GET` and `HEAD`, the dashboard's pages without private data, and the API routes in
    /// [`PUBLIC_API`].
    Public,
    /// The listener cloud workers reach from the internet (`IGNITE_HUB_CLOUD_LISTEN`): only the
    /// routes in [`ignite_core::protocol::cloud::CLOUD_ROUTES`], and 404 for everything else.
    Cloud,
}

impl Listener {
    /// Whether the listener answers only `GET` and `HEAD`.
    pub fn read_only(self) -> bool {
        self == Listener::Public
    }

    /// Whether the listener may serve private data and the dashboard's edit controls.
    pub fn private(self) -> bool {
        self == Listener::Private
    }

    /// The most requests the listener answers at the same time.
    pub fn max_threads(self) -> usize {
        match self {
            Listener::Private | Listener::Public => MAX_REQUEST_THREADS,
            Listener::Cloud => MAX_CLOUD_THREADS,
        }
    }
}

/// Where and how the hub serves.
#[derive(Clone, Debug)]
pub struct HubServer {
    pub config: Config,
    /// The address to listen on, such as `127.0.0.1:7345`; port 0 picks a free one.
    pub listen: String,
    pub database: PathBuf,
    /// The HTML shown at the left of every dashboard page's header in place of the name
    /// "Ignite": the contents of the file `[hub] wordmark` names, or `None` for the name.
    pub wordmark: Option<String>,
}

impl HubServer {
    /// Serves until the process ends.
    pub fn serve(&self) -> io::Result<()> {
        self.start()?.wait();
        Ok(())
    }

    /// Opens the database and starts serving the private listener in the background.
    pub fn start(&self) -> io::Result<RunningHub> {
        self.start_as(Listener::Private)
    }

    /// Like [`HubServer::start`], also checking `staging` in `repo` before releasing a lapsed
    /// cloud claim.
    pub fn start_with_repo(&self, repo: PathBuf) -> io::Result<RunningHub> {
        let github_repository = self.github_repository(&repo);
        let staging = crate::staging_landings::StagingRepo {
            repo,
            remote: self.config.repository.remote.clone(),
            staging: self.config.repository.staging.clone(),
            test_paths: self.config.repository.test_paths.clone(),
        };
        self.start_with(Listener::Private, None, Some(staging), github_repository)
    }

    /// Like [`HubServer::start`], but the server answers only `GET` and `HEAD` requests and
    /// serves only the API routes in [`PUBLIC_API`], so it is safe to publish beyond the private
    /// network (Tailscale Funnel).
    pub fn start_read_only(&self) -> io::Result<RunningHub> {
        self.start_as(Listener::Public)
    }

    /// Like [`HubServer::start_read_only`], with dashboard commit links for `repo`.
    pub fn start_read_only_with_repo(&self, repo: &Path) -> io::Result<RunningHub> {
        self.start_with(Listener::Public, None, None, self.github_repository(repo))
    }

    fn github_repository(&self, repo: &Path) -> Option<String> {
        ignite_git::refs::github_repository(repo, &self.config.repository.remote)
    }

    /// Starts serving as `listener` in the background. Only the private listener seeds the
    /// fleet settings from `ignite.toml` and publishes the capability tables dispatch reads
    /// (`routes::dispatch::Routing`). A cloud listener started this way has no checkout to
    /// push a session's saved work from, and answers 503 to it; see [`HubServer::start_cloud`].
    pub fn start_as(&self, listener: Listener) -> io::Result<RunningHub> {
        self.start_with(listener, None, None, None)
    }

    /// Starts the cloud listener, which pushes the bundles of saved work that cloud sessions
    /// send from the checkout `repo` to the remote of `ignite.toml`.
    pub fn start_cloud(&self, repo: PathBuf) -> io::Result<RunningHub> {
        let target = routes::cloud::BundleTarget {
            repo,
            remote: self.config.repository.remote.clone(),
            saved_prefix: self.config.repository.saved_prefix().to_owned(),
            staging: self.config.repository.staging.clone(),
            master: self.config.repository.master.clone(),
        };
        self.start_with(Listener::Cloud, Some(target), None, None)
    }

    fn start_with(
        &self,
        listener: Listener,
        bundles: Option<routes::cloud::BundleTarget>,
        staging: Option<crate::staging_landings::StagingRepo>,
        github_repository: Option<String>,
    ) -> io::Result<RunningHub> {
        let mut first = hub::open(&self.database).map_err(io::Error::other)?;
        if listener == Listener::Private {
            let now = SystemClock.now();
            routes::fleet::seed(&mut first, &self.config, now).map_err(io::Error::other)?;
            routes::dispatch::Routing::from_config(&self.config)
                .publish(&first)
                .map_err(io::Error::other)?;
            hub::fleet_settings::migrate_pauses(&mut first, now).map_err(io::Error::other)?;
        }
        // The cloud listener's server listens on the loopback address behind its relay.
        let listen = if listener == Listener::Cloud {
            "127.0.0.1:0"
        } else {
            self.listen.as_str()
        };
        let server = Server::http(listen).map_err(io::Error::other)?;
        let address = server
            .server_addr()
            .to_ip()
            .ok_or_else(|| io::Error::other("the hub must listen on an IP address"))?;
        let server = Arc::new(server);
        let shared = Arc::new(Shared {
            project: self.config.hub.project.clone(),
            aliases: self.config.hub.aliases.clone(),
            wordmark: self.wordmark.clone(),
            github_repository,
            rules: self.config.rules.clone(),
            test_paths: self.config.repository.test_paths.clone(),
            worker_pool: self.config.pool.clone(),
            actions: self.config.actions.clone(),
            tip_billions: self.config.tip.billions,
            database: self.database.clone(),
            attachments: AttachmentFiles::beside(
                &self.database,
                self.config.hub.attachment_budget_bytes(),
            ),
            artifacts: ArtifactFiles::beside(
                &self.database,
                ignite_core::protocol::artifacts::budget_bytes(self.config.hub.artifact_budget_gb),
            )
            // Uploads apply the keep rule here; the mirror runs from upkeep, which knows the
            // repository checkout its command resolves against.
            .with_keep(self.config.hub.artifact_keep.clone()),
            pool: Mutex::new(Pool {
                idle: vec![first],
                open: 1,
            }),
            returned: Condvar::new(),
            active: AtomicUsize::new(0),
            listener,
            evaluations: EvaluationGate::default(),
            cloud: cloud::CloudState::beside(&self.database, bundles),
            staging,
            delegations: crate::delegations::Delegations::for_database(&self.database),
        });
        let accepting = Arc::clone(&server);
        let thread = thread::spawn(move || {
            for request in accepting.incoming_requests() {
                if shared.active.fetch_add(1, Ordering::SeqCst) >= listener.max_threads() {
                    shared.active.fetch_sub(1, Ordering::SeqCst);
                    let busy = tiny_http::Response::from_string("{\"error\":\"the hub is busy\"}")
                        .with_status_code(503);
                    let _ = request.respond(busy);
                    continue;
                }
                let shared = Arc::clone(&shared);
                thread::spawn(move || {
                    answer(&shared, request);
                    shared.active.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        let gateway = if listener == Listener::Cloud {
            let gateway = match gateway::start(&self.listen, address, MAX_CLOUD_THREADS) {
                Ok(gateway) => gateway,
                Err(error) => {
                    server.unblock();
                    let _ = thread.join();
                    return Err(error);
                }
            };
            Some(gateway)
        } else {
            None
        };
        Ok(RunningHub {
            address: gateway.as_ref().map_or(address, gateway::Gateway::address),
            server,
            thread,
            gateway,
        })
    }
}

/// A hub serving in the background.
pub struct RunningHub {
    address: SocketAddr,
    server: Arc<Server>,
    thread: JoinHandle<()>,
    /// The relay in front of the cloud listener.
    gateway: Option<gateway::Gateway>,
}

impl RunningHub {
    /// The address it listens on, with the port it was given.
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Stops accepting requests. Requests already being answered finish on their own threads.
    pub fn stop(self) {
        if let Some(gateway) = self.gateway {
            gateway.stop();
        }
        self.server.unblock();
        let _ = self.thread.join();
    }

    /// Blocks until the accept loop ends. That happens after [`RunningHub::stop`], and also on
    /// its own: `tiny_http` ends its accept thread at the first accept error, such as running
    /// out of file descriptors, and never accepts again, so a caller that expects the hub to
    /// serve forever treats a return from this as a failure.
    pub fn wait(self) {
        let _ = self.thread.join();
        // The relay in front would only refuse connections now.
        if let Some(gateway) = self.gateway {
            gateway.stop();
        }
    }
}

struct Shared {
    project: String,
    /// Older names of the project, which redirect to `project`.
    aliases: Vec<String>,
    /// See [`HubServer::wordmark`].
    wordmark: Option<String>,
    github_repository: Option<String>,
    /// The improvement rules' settings, evaluated when records or efficiency rows arrive.
    rules: Rules,
    test_paths: Vec<String>,
    database: PathBuf,
    /// The image files attached to tickets, beside the database.
    attachments: AttachmentFiles,
    /// The build artifacts, beside the database.
    artifacts: ArtifactFiles,
    /// Idle connections and how many are open; a request takes one, opens a new one while
    /// fewer than [`MAX_CONNECTIONS`] are open, and gives it back.
    pool: Mutex<Pool>,
    /// Signalled when a connection comes back or closes.
    returned: Condvar,
    /// Requests being answered now.
    active: AtomicUsize,
    /// Which listener this is, which decides what it serves.
    listener: Listener,
    /// Lets one evaluation of the improvement rules run at a time; see [`evaluate_rules`].
    evaluations: EvaluationGate,
    /// `[pool]` from `ignite.toml`, which names the model each provider runs for each tier.
    worker_pool: PoolConfig,
    /// `[actions]` from `ignite.toml`: the dashboard's action buttons.
    actions: Actions,
    /// `[tip] billions` from `ignite.toml`: the tip round's budget, for the Checks page.
    tip_billions: Option<f64>,
    /// The cloud listener's rate limits and files.
    cloud: cloud::CloudState,
    /// The checkout checked for already-landed commits before releasing a lapsed cloud claim.
    staging: Option<crate::staging_landings::StagingRepo>,
    /// The delegated commands in flight, shared with the other listeners of this database.
    delegations: Arc<crate::delegations::Delegations>,
}

struct Pool {
    idle: Vec<Connection>,
    open: usize,
}

impl Shared {
    fn connection(&self) -> Result<Connection, Response> {
        let deadline = Instant::now() + CONNECTION_WAIT;
        let mut pool = self.pool.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some(conn) = pool.idle.pop() {
                return Ok(conn);
            }
            if pool.open < MAX_CONNECTIONS {
                pool.open += 1;
                drop(pool);
                return hub::open(&self.database).map_err(|e| {
                    self.discard();
                    failure(500, &e.to_string())
                });
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(failure(503, "the hub is busy"));
            }
            pool = self
                .returned
                .wait_timeout(pool, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    fn give_back(&self, conn: Connection) {
        self.pool
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .idle
            .push(conn);
        self.returned.notify_one();
    }

    /// Records that a connection was closed instead of given back.
    fn discard(&self) {
        let mut pool = self.pool.lock().unwrap_or_else(PoisonError::into_inner);
        pool.open = pool.open.saturating_sub(1);
        drop(pool);
        self.returned.notify_one();
    }
}

fn answer(shared: &Shared, mut http: tiny_http::Request) {
    let now = SystemClock.now();
    let path = http.url().split('?').next().unwrap_or_default().to_owned();
    if let Some(reply) = artifact(shared, &mut http, &path) {
        let _ = http.respond(reply);
        return;
    }
    let method = http.method().to_string();
    let started = Instant::now();
    ignite_store::hub::write_queue::take_waited();
    let response = respond(shared, &mut http, now);
    // A `/feed` request waits for changes on purpose, up to the time it asks for.
    if !path.ends_with("/feed") {
        log_slow(&format!("{method} {path} ({})", response.status), started);
    }
    let new_records = path.ends_with("/api/records") || path.ends_with("/api/metrics/import");
    let evaluate = new_records && response.status == 200;
    let mut reply = tiny_http::Response::from_data(response.body).with_status_code(response.status);
    let headers =
        std::iter::once(("Content-Type", response.content_type.to_owned())).chain(response.headers);
    for (name, value) in headers {
        if let Ok(header) = Header::from_bytes(name.as_bytes(), value.as_bytes()) {
            reply.add_header(header);
        }
    }
    let _ = http.respond(reply);
    if evaluate {
        evaluate_rules(shared, now);
    }
}

/// The answer to a request for one artifact's bytes, streamed by `routes::artifacts` before any
/// body is read, or `None` for any other request. A write on the public listener is left to
/// [`respond`], which refuses it, and the cloud listener serves no artifacts.
fn artifact(
    shared: &Shared,
    http: &mut tiny_http::Request,
    path: &str,
) -> Option<tiny_http::ResponseBox> {
    let path = percent_decode(path);
    let api = api_path(&path, &shared.project)?;
    let name = routes::artifacts::streamed(api)?;
    let reads = matches!(http.method().as_str(), "GET" | "HEAD");
    let served = match shared.listener {
        Listener::Private => true,
        Listener::Public => reads && public_api(api),
        Listener::Cloud => false,
    };
    if !served {
        return None;
    }
    let authorized = |http: &tiny_http::Request| {
        let header = |name: &str| {
            http.headers()
                .iter()
                .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
                .map(|h| h.value.as_str())
        };
        let Ok(conn) = shared.connection() else {
            return false;
        };
        let writer = auth::authorize(&conn, header("authorization"), header("x-actor"));
        shared.give_back(conn);
        writer.is_ok()
    };
    let private = shared.listener.private();
    Some(routes::artifacts::stream(
        http,
        name,
        private,
        authorized,
        &shared.artifacts,
    ))
}

/// Evaluates the improvement rules after new records or efficiency rows have been stored and
/// answered, so the machine that sent them does not wait. A failed evaluation leaves the rows
/// stored, and a later arrival tries again.
///
/// An evaluation reads every efficiency row, which takes minutes once the `metrics` table is
/// gigabytes. So [`EvaluationGate`] lets only one run at a time and starts a new one at most every
/// [`EVALUATION_RETRY`], even after a failure. Before this, each arrival started another
/// evaluation while earlier ones were still reading, and their reads slowed the dispatch
/// transaction until other writers failed with `database is locked`.
fn evaluate_rules(shared: &Shared, now: Timestamp) {
    shared.evaluations.run(Instant::now(), || {
        let Ok(mut conn) = shared.connection() else {
            return;
        };
        let started = Instant::now();
        ignite_store::hub::write_queue::take_waited();
        if let Err(error) = rules::filing::evaluate_if_due(&mut conn, &shared.rules, now) {
            eprintln!("ignite hub: evaluating the improvement rules failed: {error}");
        }
        log_slow("evaluating the improvement rules", started);
        shared.give_back(conn);
    });
}

/// A request or task that takes this long is named on standard error. Writers wait at most 20 s
/// for SQLite's write lock, so naming what takes this long shows which writer made others fail
/// with `database is locked`.
const SLOW_REQUEST: Duration = Duration::from_secs(2);

/// Names `what` on standard error when it took [`SLOW_REQUEST`] or more since `started`.
fn log_slow(what: &str, started: Instant) {
    let took = started.elapsed();
    // Given apart, so the request that held the lock shows a short wait and those behind it long
    // ones.
    let waited = ignite_store::hub::write_queue::take_waited();
    if took >= SLOW_REQUEST {
        eprintln!(
            "ignite hub: slow: {what} took {:.1} s, {:.1} s of it waiting for the write lock",
            took.as_secs_f64(),
            waited.as_secs_f64()
        );
    }
}

/// When the improvement rules were last tried, locked while an evaluation runs.
#[derive(Default)]
struct EvaluationGate {
    started: Mutex<Option<Instant>>,
}

impl EvaluationGate {
    /// Calls `evaluate` unless an evaluation is running or one started less than
    /// [`EVALUATION_RETRY`] before `now`, whether or not it succeeded. Returns whether it ran.
    fn run(&self, now: Instant, evaluate: impl FnOnce()) -> bool {
        let mut started = match self.started.try_lock() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return false,
        };
        if started.is_some_and(|at| now.saturating_duration_since(at) < EVALUATION_RETRY) {
            return false;
        }
        *started = Some(now);
        evaluate();
        true
    }
}

fn respond(shared: &Shared, http: &mut tiny_http::Request, now: Timestamp) -> Response {
    let url = http.url().to_owned();
    let (path, query) = url.split_once('?').unwrap_or((url.as_str(), ""));
    let path = percent_decode(path);
    if shared.listener == Listener::Cloud {
        return cloud::respond(shared, http, &path, query, now);
    }
    if shared.listener.read_only() && !matches!(http.method().as_str(), "GET" | "HEAD") {
        return failure(405, "this listener is read-only");
    }
    // The stylesheet, script, service worker and icons live at the hub's root.
    if let Some(file) = dashboard::serve::static_file(http.method().as_str(), &path) {
        return file;
    }
    if let Some(redirect) = dashboard::serve::alias_redirect(
        &path,
        &parse_query(query),
        &shared.project,
        &shared.aliases,
    ) {
        return redirect;
    }
    let api = api_path(&path, &shared.project);
    // Not cached, like the dashboard's own 404 page, so a cache never keeps the refusal.
    if shared.listener == Listener::Public && api.is_some_and(|api| !public_api(api)) {
        return failure(404, "Unknown route").with_header("Cache-Control", "no-store".to_owned());
    }
    let headers: Vec<(String, String)> = http
        .headers()
        .iter()
        .map(|h| {
            (
                h.field.as_str().as_str().to_ascii_lowercase(),
                h.value.as_str().to_owned(),
            )
        })
        .collect();
    let method = http.method().as_str().to_owned();
    let conn = match shared.connection() {
        Ok(conn) => conn,
        Err(response) => return response,
    };
    let header = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    };
    // The token is checked before any body is read, so a request without one cannot make the
    // hub buffer more than a small body.
    let (writer, editable) = writer(&conn, shared.listener, api, &method, &header);
    let limit = if writer.is_some() {
        MAX_BODY
    } else {
        MAX_UNAUTHENTICATED_BODY
    };
    let mut body = Vec::new();
    if http
        .body_length()
        .is_some_and(|length| length as u64 > limit)
    {
        shared.give_back(conn);
        return failure(413, "the request body is too large");
    }
    if http
        .as_reader()
        .take(limit + 1)
        .read_to_end(&mut body)
        .is_err()
    {
        shared.give_back(conn);
        return failure(400, "could not read the request body");
    }
    if body.len() as u64 > limit {
        shared.give_back(conn);
        return failure(413, "the request body is too large");
    }
    let mut request = Request {
        method,
        path: String::new(),
        query: parse_query(query),
        writer,
        body,
        headers,
    };
    let (response, conn) = if let Some(api) = api {
        api.clone_into(&mut request.path);
        caught(conn, |conn| api_route(conn, &request, shared, now))
    } else {
        path.clone_into(&mut request.path);
        caught(conn, |conn| page(conn, &request, shared, editable, now))
    };
    match conn {
        Some(conn) => shared.give_back(conn),
        None => shared.discard(),
    }
    if request.method != "GET" && request.method != "HEAD" {
        routes::feed::notify();
    }
    response
}

/// The API route a path names, or `None` for a dashboard page. The API is under
/// `/<project>/api`, and every other address is a dashboard page at the root, except that the
/// pages' script follows the change feed at `api/feed` and reads and presses the action buttons
/// at `api/actions` relative to the root.
fn api_path<'p>(path: &'p str, project: &str) -> Option<&'p str> {
    path.strip_prefix('/')
        .and_then(|p| p.strip_prefix(project))
        .and_then(|rest| rest.strip_prefix("/api"))
        .filter(|api| api.is_empty() || api.starts_with('/'))
        .or_else(|| {
            path.strip_prefix("/api")
                .filter(|api| *api == "/feed" || *api == "/actions" || api.starts_with("/actions/"))
        })
}

/// Who may write with this request, and whether its pages carry the dashboard's edit controls.
/// A machine writes with its token. The dashboard's edit controls write as the Tailscale user, on
/// the private listener for ticket edits, fleet settings and action buttons (see `auth`).
fn writer<'h>(
    conn: &Connection,
    listener: Listener,
    api: Option<&str>,
    method: &str,
    header: &impl Fn(&str) -> Option<&'h str>,
) -> (Option<auth::Writer>, bool) {
    let login = header("tailscale-user-login").filter(|_| listener.private());
    let writer = auth::authorize(conn, header("authorization"), header("x-actor"))
        .ok()
        .or_else(|| {
            (api == Some("/batch")
                || (api == Some("/fleet") && method == "PUT")
                || (api == Some("/actions/runs") && method == "POST"))
                .then(|| auth::dashboard_writer(login, header(auth::DASHBOARD_HEADER)))
                .flatten()
        });
    (writer, auth::dashboard_editor(login).is_some())
}

/// Runs a route, turning a panic into a 500. The connection of a route that panicked is dropped,
/// since it may be inside a transaction.
fn caught(
    mut conn: Connection,
    route: impl FnOnce(&mut Connection) -> Response,
) -> (Response, Option<Connection>) {
    match panic::catch_unwind(AssertUnwindSafe(|| route(&mut conn))) {
        Ok(response) => (response, Some(conn)),
        Err(cause) => {
            let message = cause
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| cause.downcast_ref::<&str>().copied())
                .unwrap_or("the route panicked");
            (failure(500, message), None)
        }
    }
}

/// Tries each API module in turn. Some answer only on the private listener.
fn api_route(
    conn: &mut Connection,
    request: &Request,
    shared: &Shared,
    now: Timestamp,
) -> Response {
    let private = shared.listener.private();
    let attachments = &shared.attachments;
    routes::tickets::handle(conn, request, now)
        .or_else(|| routes::attachments::handle(conn, request, private, attachments, now))
        .or_else(|| routes::artifacts::handle(request, private, &shared.artifacts))
        .or_else(|| routes::feed::handle(conn, request, private, now))
        .or_else(|| routes::fleet::handle(conn, request, now))
        .or_else(|| routes::checks::handle(conn, request, now))
        .or_else(|| routes::efficiency::handle(conn, request, private))
        .or_else(|| routes::ledger::handle(conn, request, now))
        .or_else(|| routes::listings::handle(conn, request, now))
        .or_else(|| routes::verdicts::handle(conn, request, now))
        .or_else(|| routes::tip_rounds::handle(conn, request, now))
        .or_else(|| routes::versions::handle(conn, request, now))
        .or_else(|| routes::emergency_now::handle(conn, request, now))
        .or_else(|| routes::check_state::handle(conn, request, now))
        .or_else(|| routes::dispatch::handle(conn, request, now, &shared.test_paths))
        .or_else(|| routes::commands::handle(conn, request, now))
        .or_else(|| routes::actions::handle(conn, request, &shared.actions, now))
        .or_else(|| routes::transcripts::handle(conn, request, private, now))
        .or_else(|| {
            routes::cloud::handle_private_with_staging(conn, request, shared.staging.as_ref(), now)
        })
        .or_else(|| {
            private
                .then(|| {
                    routes::cloud::cloud_delegation::private(&shared.delegations, request, now)
                })
                .flatten()
        })
        .unwrap_or_else(|| failure(404, "Unknown route"))
}

/// The dashboard's pages, which [`dashboard::serve::serve`] routes and renders from the request
/// path. `editable` pages carry the controls that edit tickets.
fn page(
    conn: &mut Connection,
    request: &Request,
    shared: &Shared,
    editable: bool,
    now: Timestamp,
) -> Response {
    // An attachment's file, which only the private listener serves (see `routes::attachments`).
    if let Some(sha256) = request.path.strip_prefix("/attachments/") {
        return routes::attachments::serve_file(
            conn,
            request,
            sha256,
            shared.listener.private(),
            &shared.attachments,
        );
    }
    dashboard::serve::serve_with(
        conn,
        request,
        &dashboard::serve::Site {
            project: &shared.project,
            wordmark: shared.wordmark.as_deref(),
            github_repository: shared.github_repository.as_deref(),
            editable,
            private: shared.listener.private(),
            pool: Some(&shared.worker_pool),
            actions: Some(&shared.actions),
            tip_billions: shared.tip_billions,
            local_offset_minutes: ignite_os::system::local_offset_minutes(),
        },
        now,
    )
    .unwrap_or_else(|| failure(404, "Unknown route"))
}

fn parse_query(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let decode = |text: &str| percent_decode(&text.replace('+', " "));
            (decode(key), decode(value))
        })
        .collect()
}

/// Decodes `%XX` escapes; a malformed escape is kept as it is.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let escape = (bytes[index] == b'%')
            .then(|| bytes.get(index + 1..index + 3))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        if let Some(byte) = escape {
            decoded.push(byte);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn failure(status: u16, message: &str) -> Response {
    Response::json(status, &json!({ "error": message }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_parameters_are_decoded_and_keep_their_order() {
        assert_eq!(
            parse_query("label=a&search=two+words%21&label=b&ready"),
            [
                ("label".to_owned(), "a".to_owned()),
                ("search".to_owned(), "two words!".to_owned()),
                ("label".to_owned(), "b".to_owned()),
                ("ready".to_owned(), String::new()),
            ]
        );
        assert_eq!(percent_decode("/tickets/a%2E1%zz"), "/tickets/a.1%zz");
    }

    #[test]
    fn rule_evaluations_run_one_at_a_time_and_not_again_within_the_retry() {
        let gate = EvaluationGate::default();
        let start = Instant::now();
        // An arrival while an evaluation runs starts none.
        let mut nested = None;
        assert!(gate.run(start, || nested = Some(gate.run(start, || {}))));
        assert_eq!(nested, Some(false));
        // Nor does the next arrival right after it.
        assert!(!gate.run(start, || {}));
        // An evaluation that failed is not tried again until the retry interval has passed.
        let mut conn = ignite_store::hub::open_in_memory().unwrap();
        conn.execute("ALTER TABLE findings RENAME TO findings_away", [])
            .unwrap();
        let later = start + EVALUATION_RETRY;
        let mut failed = false;
        assert!(gate.run(later, || {
            failed = rules::filing::evaluate_if_due(
                &mut conn,
                &ignite_core::config::Rules::default(),
                SystemClock.now(),
            )
            .is_err();
        }));
        assert!(failed);
        let almost = later + EVALUATION_RETRY.saturating_sub(Duration::from_secs(1));
        assert!(!gate.run(almost, || {}));
        assert!(gate.run(later + EVALUATION_RETRY, || {}));
    }

    #[test]
    fn wait_returns_when_the_accept_loop_ends_by_itself() {
        let dir = ignite_core::test_files::temp_dir()
            .join(format!("ignite-hub-wait-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let hub = HubServer {
            config: Config::parse(
                "ignite.toml",
                "[repository]\nremote = \"origin\"\nstaging = \"staging\"\n\
                 master = \"master\"\ntrees = \"trees\"\nchecks = \"checks\"\n\
                 [hub]\nurl = \"http://localhost:1\"\nproject = \"test\"\n\
                 [gate]\nthreshold = 0.01\ncap = 10\n\
                 [machine.local]\nticket_trees = 4\nlanding_trees = 1\n",
            )
            .unwrap(),
            listen: "127.0.0.1:0".to_owned(),
            database: dir.join("hub.db"),
            wordmark: None,
        }
        .start()
        .unwrap();
        // `unblock` ends `incoming_requests` the way a failed accept does.
        let server = Arc::clone(&hub.server);
        let (ended, ends) = std::sync::mpsc::channel();
        thread::spawn(move || {
            hub.wait();
            let _ = ended.send(());
        });
        assert!(ends.recv_timeout(Duration::from_millis(200)).is_err());
        server.unblock();
        ends.recv_timeout(Duration::from_secs(10))
            .expect("wait returns once the accept loop has ended");
        let _ = std::fs::remove_dir_all(dir);
    }
}
