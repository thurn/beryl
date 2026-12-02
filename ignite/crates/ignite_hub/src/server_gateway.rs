//! The front of the cloud listener: a TCP relay that gives each request the socket timeouts
//! `tiny_http` cannot (see the module comment of [`super`]).
//!
//! The relay accepts a connection, reads one request's head within [`READ_TIMEOUT`] and then its
//! body, waiting at most [`READ_TIMEOUT`] for each part of it, and passes the request to the
//! cloud listener's `tiny_http` server on the loopback address with `Connection: close`, so that
//! the server closes the connection after its answer. It then relays the answer and closes. A
//! client that stalls is dropped after [`READ_TIMEOUT`], so it holds a connection for no longer.
//!
//! The relay serves at most `max_connections` connections at once and answers 503 to the next.
//! It requires a `Content-Length` for a body (411 without one) and answers `100 Continue` itself
//! to a client that asks for it.

use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// The longest a client may take to send a request's head, and the longest it may pause while
/// sending its body.
pub const READ_TIMEOUT: Duration = Duration::from_secs(30);

/// The largest request head the relay reads.
const MAX_HEAD: usize = 16 * 1024;

/// The largest body the relay passes on; the routes check their own, smaller limits.
const MAX_BODY: u64 = super::routes::cloud::MAX_TRANSCRIPT_BYTES + 1024 * 1024;

/// How long the relay waits to connect to the server behind it.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// A relay accepting connections in the background.
pub(super) struct Gateway {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

/// Starts relaying connections to `listen` to the server at `inner`.
pub(super) fn start(
    listen: &str,
    inner: SocketAddr,
    max_connections: usize,
) -> io::Result<Gateway> {
    let listener = TcpListener::bind(listen)?;
    let address = listener.local_addr()?;
    let stop = Arc::new(AtomicBool::new(false));
    let stopping = Arc::clone(&stop);
    let open = Arc::new(AtomicUsize::new(0));
    let thread = thread::spawn(move || {
        for stream in listener.incoming() {
            if stopping.load(Ordering::SeqCst) {
                break;
            }
            let Ok(stream) = stream else {
                // Unlike `tiny_http`, keep accepting after an error such as running out of file
                // descriptors, after a pause so a lasting error does not spin.
                thread::sleep(Duration::from_millis(100));
                continue;
            };
            if open.fetch_add(1, Ordering::SeqCst) >= max_connections {
                open.fetch_sub(1, Ordering::SeqCst);
                let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
                answer(stream, 503);
                continue;
            }
            let open = Arc::clone(&open);
            thread::spawn(move || {
                let _ = relay(stream, inner);
                open.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });
    Ok(Gateway {
        address,
        stop,
        thread,
    })
}

impl Gateway {
    pub(super) fn address(&self) -> SocketAddr {
        self.address
    }

    /// Stops accepting connections; those being relayed finish on their own threads.
    pub(super) fn stop(self) {
        self.stop.store(true, Ordering::SeqCst);
        let mut wake = self.address;
        if wake.ip().is_unspecified() {
            wake.set_ip(std::net::Ipv4Addr::LOCALHOST.into());
        }
        let _ = TcpStream::connect_timeout(&wake, CONNECT_TIMEOUT);
        let _ = self.thread.join();
    }
}

/// Relays one request from `client` to `inner` and its answer back.
fn relay(mut client: TcpStream, inner: SocketAddr) -> io::Result<()> {
    client.set_write_timeout(Some(READ_TIMEOUT))?;
    let deadline = Instant::now() + READ_TIMEOUT;
    let mut head = Vec::new();
    let mut buffer = [0_u8; 16 * 1024];
    let body_start = loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            answer(client, 408);
            return Ok(());
        }
        client.set_read_timeout(Some(left))?;
        let count = match client.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(count) => count,
            Err(error) if timed_out(&error) => {
                answer(client, 408);
                return Ok(());
            }
            Err(error) => return Err(error),
        };
        head.extend_from_slice(&buffer[..count]);
        if let Some(end) = head.windows(4).position(|window| window == b"\r\n\r\n") {
            break end + 4;
        }
        if head.len() > MAX_HEAD {
            answer(client, 431);
            return Ok(());
        }
    };
    let request = match rewrite(&head[..body_start]) {
        Ok(request) => request,
        Err(status) => {
            answer(client, status);
            return Ok(());
        }
    };
    if request.continues {
        client.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
    }
    let mut upstream = TcpStream::connect_timeout(&inner, CONNECT_TIMEOUT)?;
    upstream.write_all(&request.head)?;
    client.set_read_timeout(Some(READ_TIMEOUT))?;
    let early = &head[body_start..];
    let first = early
        .len()
        .min(usize::try_from(request.length).unwrap_or(usize::MAX));
    let mut left = request.length - first as u64;
    // A server that answers before it has read the whole body (a 413, say) closes its side, and
    // the answer is still relayed.
    let mut forwarding = upstream.write_all(&early[..first]).is_ok();
    while forwarding && left > 0 {
        let want = buffer
            .len()
            .min(usize::try_from(left).unwrap_or(usize::MAX));
        let count = client.read(&mut buffer[..want])?;
        if count == 0 {
            return Ok(());
        }
        forwarding = upstream.write_all(&buffer[..count]).is_ok();
        left -= count as u64;
    }
    io::copy(&mut upstream, &mut client)?;
    let _ = client.shutdown(Shutdown::Both);
    Ok(())
}

/// A request head as the relay passes it on.
struct Rewritten {
    head: Vec<u8>,
    /// The body's length from `Content-Length`, 0 without one.
    length: u64,
    /// Whether the client sent `Expect: 100-continue`.
    continues: bool,
}

/// The request head `head` with its connection headers replaced by `Connection: close`, or the
/// status to refuse it with.
fn rewrite(head: &[u8]) -> Result<Rewritten, u16> {
    let text = std::str::from_utf8(head).map_err(|_| 400_u16)?;
    let mut lines = text.split("\r\n").filter(|line| !line.is_empty());
    let first = lines.next().ok_or(400_u16)?;
    let mut out = format!("{first}\r\n");
    let mut length = None;
    let mut continues = false;
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(400_u16)?;
        let value = value.trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "connection" | "keep-alive" | "proxy-connection" | "upgrade" => continue,
            "transfer-encoding" => return Err(411),
            "expect" => {
                continues = value.eq_ignore_ascii_case("100-continue");
                continue;
            }
            // Two lengths could be read differently by the relay and the server.
            "content-length" if length.is_some() => return Err(400),
            "content-length" => {
                let parsed = value.parse::<u64>().map_err(|_| 400_u16)?;
                if parsed > MAX_BODY {
                    return Err(413);
                }
                length = Some(parsed);
            }
            _ => {}
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    out.push_str("Connection: close\r\n\r\n");
    Ok(Rewritten {
        head: out.into_bytes(),
        length: length.unwrap_or(0),
        continues,
    })
}

fn timed_out(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

/// Answers `status` with no body and closes.
fn answer(mut stream: TcpStream, status: u16) {
    let reason = match status {
        400 => "Bad Request",
        408 => "Request Timeout",
        411 => "Length Required",
        413 => "Content Too Large",
        431 => "Request Header Fields Too Large",
        _ => "Service Unavailable",
    };
    let reply =
        format!("HTTP/1.1 {status} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    let _ = stream.write_all(reply.as_bytes());
    let _ = stream.shutdown(Shutdown::Both);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_head_passed_on_closes_the_connection_and_keeps_the_rest() {
        let head = b"PUT /cloud/v1/transcript HTTP/1.1\r\nHost: hub\r\nConnection: keep-alive\r\n\
                     Expect: 100-continue\r\nContent-Length: 12\r\nAuthorization: Bearer x\r\n\r\n";
        let rewritten = rewrite(head).unwrap();
        assert_eq!(
            String::from_utf8(rewritten.head).unwrap(),
            "PUT /cloud/v1/transcript HTTP/1.1\r\nHost: hub\r\nContent-Length: 12\r\n\
             Authorization: Bearer x\r\nConnection: close\r\n\r\n"
        );
        assert_eq!(rewritten.length, 12);
        assert!(rewritten.continues);
        let chunked = b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n";
        assert_eq!(rewrite(chunked).err(), Some(411));
        let huge = format!(
            "POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            MAX_BODY + 1
        );
        assert_eq!(rewrite(huge.as_bytes()).err(), Some(413));
        let twice = b"POST / HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\n";
        assert_eq!(rewrite(twice).err(), Some(400));
    }
}
