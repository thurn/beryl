//! The cloud socket belongs to an attached CLI command. Keep its process alive until every
//! admitted connection has answered, including the gate clients whose verb processes still call
//! the host between requests. Admission and the decision to close share the same lock.

use std::io::{self, BufRead as _, BufReader};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;

use ignite_core::protocol::client::{Exit, Reply, Request};
use ignite_os::ipc::{Ipc as _, Listener, Stream};

use super::{Cut, REQUEST_TIMEOUT, Server, Starting, exchange_on, serve_connections};
use crate::handles::lock;

/// Asked before sending a command, so a caller racing socket shutdown knows it can retry even
/// if its connection closes before the listener reads it. Host calls keep their existing wire
/// format and share the lifetime of their gate's waiting connection.
pub(super) const ADMISSION: &str = "cloud-admission\n";

/// Runs the owning command and keeps serving until all admitted connections have replied.
pub fn serve_cloud(
    server: Arc<Server>,
    socket: &str,
    listener: Box<dyn Listener>,
    command: impl FnOnce() -> Reply,
) -> Reply {
    let serving = match CloudListener::start(server, listener) {
        Ok(serving) => serving,
        Err(error) => {
            return Reply::text(
                Exit::Usage,
                format!("failed   cannot start the cloud daemon's listener: {error}"),
            );
        }
    };
    let reply = command();
    serving.owner_finished();
    serving.stop_when_idle(socket);
    reply
}

/// Sends a cloud command after the listener admits it, with the same reply and reattachment
/// protocol as a fleet command. A failure before admission is a refusal with a safe retry.
pub fn exchange_cloud(
    socket: &str,
    req: &Request,
    progress: Option<&mut dyn FnMut(&str)>,
) -> Result<Reply, Cut> {
    let stream = match connect_admitted(socket) {
        Ok(stream) => stream,
        Err(error) => {
            return Ok(Reply::text(
                Exit::Unreachable,
                format!(
                    "refused  the cloud daemon did not accept `ignite {}`: {error}\n\
                     next     retry the same command",
                    req.verb
                ),
            ));
        }
    };
    exchange_on(stream, req, progress)
}

fn connect_admitted(socket: &str) -> io::Result<Box<dyn Stream>> {
    let mut stream = ignite_os::Native.connect(socket)?;
    stream.set_read_timeout(Some(REQUEST_TIMEOUT))?;
    stream.write_all(ADMISSION.as_bytes())?;
    let mut response = String::new();
    BufReader::new(&mut stream).read_line(&mut response)?;
    if response != ADMISSION {
        return Err(io::Error::new(
            io::ErrorKind::ConnectionRefused,
            "the listener closed or did not acknowledge admission",
        ));
    }
    stream.set_read_timeout(None)?;
    Ok(stream)
}

pub(in crate::server) struct CloudListener {
    requests: Arc<CloudRequests>,
    thread: JoinHandle<io::Result<()>>,
}

impl CloudListener {
    pub(in crate::server) fn start(
        server: Arc<Server>,
        listener: Box<dyn Listener>,
    ) -> io::Result<Self> {
        // The owner keeps admission open even before its own request reaches the listener.
        let requests = Arc::new(CloudRequests {
            active: Mutex::new(1),
            idle: Condvar::new(),
        });
        let accepting = requests.clone();
        let thread = std::thread::Builder::new()
            .name("ignite-cloud-listener".to_owned())
            .spawn(move || {
                let starting = Starting::serving(server);
                serve_connections(&starting, listener.as_ref(), Some(&accepting))
            })?;
        Ok(Self { requests, thread })
    }

    pub(in crate::server) fn owner_finished(&self) {
        self.requests.finished();
    }

    pub(in crate::server) fn wait_for_idle(&self) {
        let idle = self
            .requests
            .idle
            .wait_while(lock(&self.requests.active), |active| *active != 0);
        drop(idle.unwrap_or_else(PoisonError::into_inner));
    }

    pub(in crate::server) fn stop_when_idle(self, socket: &str) {
        self.wait_for_idle();
        // Wake accept if nobody else has connected since the last admitted reply.
        let _ = ignite_os::Native.connect(socket);
        let _ = self.thread.join();
    }
}

pub(super) struct CloudRequests {
    /// Zero closes admission permanently for this listener.
    active: Mutex<usize>,
    idle: Condvar,
}

impl CloudRequests {
    pub(super) fn closed(&self) -> bool {
        *lock(&self.active) == 0
    }

    pub(super) fn admit(self: &Arc<Self>) -> Option<ActiveRequest> {
        let mut active = lock(&self.active);
        if *active == 0 {
            return None;
        }
        *active += 1;
        Some(ActiveRequest(self.clone()))
    }

    fn finished(&self) {
        let mut active = lock(&self.active);
        *active -= 1;
        if *active == 0 {
            self.idle.notify_all();
        }
    }
}

pub(super) struct ActiveRequest(Arc<CloudRequests>);

impl Drop for ActiveRequest {
    fn drop(&mut self) {
        self.0.finished();
    }
}
