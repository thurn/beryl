//! Downloading a build pack's parts and unpacking them as they arrive.
//!
//! A pack is about 6.7 GB compressed and over 30 GB unpacked. A Codex Cloud container has a
//! 32 GiB disk, and `ignite start` there once failed with `tar: No space left on device`
//! because the parts were first joined into one compressed file beside the checkout and only
//! then unpacked. So the parts are still downloaded in parallel with `curl`, but a thread feeds
//! each one, in order and once it is complete, into `zstd -d`, and deletes it as soon as it is
//! fed: no joined file is written.
//!
//! The pack's first tar member is its manifest. [`Stream::first_member`] reads it from the
//! decompressed stream before `tar` starts, so the caller can check it and choose which
//! folders to leave out before anything is written ([`Stream::extract_rest`]).

use std::fs;
use std::io::{self, Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// The size of a tar block: each member's header, and the unit its content is padded to.
const BLOCK: usize = 512;

/// How often the feeding thread looks whether the part it waits for is complete, or whether it
/// was told to stop.
const POLL: Duration = Duration::from_millis(100);

/// A pack being downloaded into `zstd -d`, whose output is read from [`Stream::out`].
pub(super) struct Stream {
    feeder: Option<JoinHandle<Result<u64, String>>>,
    zstd: Child,
    out: Option<ChildStdout>,
    stop: Arc<AtomicBool>,
}

impl Stream {
    /// Starts downloading each of `parts` (object name and size) from `url` into `dir`, all at
    /// once, and feeding them in order into `zstd -d`.
    pub(super) fn start(url: &str, parts: &[(String, u64)], dir: &Path) -> Result<Stream, String> {
        let downloads: Vec<Download> = parts
            .iter()
            .map(|(part, bytes)| {
                let to = dir.join(part);
                let child = Command::new("curl")
                    .args(["-fsS", "--retry", "2", "-o"])
                    .arg(&to)
                    .arg(format!("{url}/{part}"))
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped())
                    .spawn();
                Download {
                    name: part.clone(),
                    to,
                    bytes: *bytes,
                    child: child.map_err(|e| format!("{part}: curl: {e}")),
                }
            })
            .collect();
        let mut zstd = match Command::new("zstd")
            .args(["-d", "-c", "-q"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(zstd) => zstd,
            Err(error) => {
                stop_all(downloads);
                return Err(format!("zstd: {error}"));
            }
        };
        let stdin = zstd.stdin.take().ok_or("zstd took no input")?;
        let out = zstd.stdout.take().ok_or("zstd gave no output")?;
        let stop = Arc::new(AtomicBool::new(false));
        let feeder = {
            let stop = Arc::clone(&stop);
            thread::spawn(move || feed(downloads, stdin, &stop))
        };
        Ok(Stream {
            feeder: Some(feeder),
            zstd,
            out: Some(out),
            stop,
        })
    }

    /// Reads the tar stream's first member, which must be the file `name` at its root, and
    /// returns its content.
    pub(super) fn first_member(&mut self, name: &str) -> Result<Vec<u8>, String> {
        let out = self
            .out
            .as_mut()
            .ok_or("the pack's stream was already read")?;
        let failed = |e: io::Error| format!("reading the pack's first member: {e}");
        let mut header = [0; BLOCK];
        out.read_exact(&mut header).map_err(failed)?;
        let field = |range: std::ops::Range<usize>| {
            let bytes = &header[range];
            let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
            String::from_utf8_lossy(&bytes[..end]).trim().to_owned()
        };
        let member = field(0..100);
        let member = member.strip_prefix("./").unwrap_or(&member);
        // A regular file's type is `0`, or NUL in tars older than POSIX.1-1988.
        let regular = matches!(header[156], b'0' | 0);
        if member != name || !regular {
            return Err(format!(
                "the pack's first member is {member:?}, not the file {name}"
            ));
        }
        let size: usize = usize::from_str_radix(&field(124..136), 8)
            .map_err(|_| format!("the pack's {name} has the size {:?}", field(124..136)))?;
        let mut content = vec![0; size.div_ceil(BLOCK) * BLOCK];
        out.read_exact(&mut content).map_err(failed)?;
        content.truncate(size);
        Ok(content)
    }

    /// Unpacks the rest of the tar stream into `into`, leaving out each folder of `exclude`
    /// and everything in it. Returns the pack's compressed size.
    pub(super) fn extract_rest(mut self, into: &Path, exclude: &[String]) -> Result<u64, String> {
        let mut out = self
            .out
            .take()
            .ok_or("the pack's stream was already read")?;
        let mut tar = Command::new("tar");
        tar.args(["-x", "-f", "-", "-C"]).arg(into);
        for dir in exclude {
            tar.arg(format!("--exclude={dir}"));
        }
        let mut tar = tar
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("tar: {e}"))?;
        let copied = tar
            .stdin
            .take()
            .map(|mut stdin| io::copy(&mut out, &mut stdin));
        // `tar` may stop reading at the end-of-archive blocks, before the padding after them;
        // the rest is drained so that `zstd` does not fail writing it.
        let _ = io::copy(&mut out, &mut io::sink());
        drop(out);
        let tar = tar.wait_with_output().map_err(|e| format!("tar: {e}"))?;
        let fed = self.join_feeder()?;
        let mut zstd_err = String::new();
        if let Some(mut stderr) = self.zstd.stderr.take() {
            let _ = stderr.read_to_string(&mut zstd_err);
        }
        let zstd = self.zstd.wait().map_err(|e| format!("zstd: {e}"))?;
        if !zstd.success() {
            return Err(format!("zstd {zstd}: {}", zstd_err.trim()));
        }
        if !tar.status.success() {
            return Err(format!(
                "tar {}: {}",
                tar.status,
                String::from_utf8_lossy(&tar.stderr).trim()
            ));
        }
        match copied {
            Some(Err(error)) if error.kind() != io::ErrorKind::BrokenPipe => {
                Err(format!("feeding tar: {error}"))
            }
            _ => Ok(fed),
        }
    }

    /// The feeding thread's result: the bytes fed, or why the download failed.
    fn join_feeder(&mut self) -> Result<u64, String> {
        match self.feeder.take().map(JoinHandle::join) {
            Some(Ok(result)) => result,
            Some(Err(_)) => Err("the thread feeding the pack's parts panicked".to_owned()),
            None => Ok(0),
        }
    }
}

impl Drop for Stream {
    /// Stops a stream that was not read to its end, such as one whose manifest says the pack
    /// cannot be used: ends `zstd` and the downloads, and waits for them.
    fn drop(&mut self) {
        if self.feeder.is_none() {
            return;
        }
        self.stop.store(true, Ordering::Relaxed);
        drop(self.out.take());
        let _ = self.zstd.kill();
        let _ = self.zstd.wait();
        let _ = self.join_feeder();
    }
}

/// One part being downloaded.
struct Download {
    name: String,
    to: PathBuf,
    bytes: u64,
    child: Result<Child, String>,
}

/// Feeds each download into `stdin` in order, once it is complete and of the size the index
/// gives, and deletes it once fed. Returns the bytes fed. On a failure, or when `stop` is set,
/// it ends the downloads left and closes `stdin`, so `zstd` sees the stream end.
fn feed(downloads: Vec<Download>, mut stdin: ChildStdin, stop: &AtomicBool) -> Result<u64, String> {
    let mut total = 0;
    let mut downloads = downloads.into_iter();
    while let Some(download) = downloads.next() {
        let result = finish(download, stop).and_then(|to| {
            let fed = fs::File::open(&to)
                .and_then(|mut part| io::copy(&mut part, &mut stdin))
                .map_err(|e| format!("feeding {} to zstd: {e}", to.display()));
            let _ = fs::remove_file(&to);
            fed
        });
        match result {
            Ok(bytes) => total += bytes,
            Err(error) => {
                stop_all(downloads.collect());
                return Err(error);
            }
        }
    }
    stdin
        .flush()
        .map_err(|e| format!("feeding zstd: {e}"))
        .map(|()| total)
}

/// Waits for `download` to complete, and returns its file when it has the size the index
/// gives.
fn finish(download: Download, stop: &AtomicBool) -> Result<PathBuf, String> {
    let Download {
        name,
        to,
        bytes,
        child,
    } = download;
    let mut child = child?;
    let status = loop {
        if stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&to);
            return Err("the unpack was stopped".to_owned());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => thread::sleep(POLL),
            Err(error) => return Err(format!("{name}: curl: {error}")),
        }
    };
    if !status.success() {
        let mut stderr = String::new();
        if let Some(mut pipe) = child.stderr.take() {
            let _ = pipe.read_to_string(&mut stderr);
        }
        let _ = fs::remove_file(&to);
        return Err(format!(
            "downloading the pack: {name}: curl {status}: {}",
            stderr.trim()
        ));
    }
    let got = fs::metadata(&to).map_or(0, |m| m.len());
    if got != bytes {
        let _ = fs::remove_file(&to);
        return Err(format!(
            "downloading the pack: {name} is {got} bytes, not {bytes}"
        ));
    }
    Ok(to)
}

/// Ends every download of `downloads` and deletes what each wrote.
fn stop_all(downloads: Vec<Download>) {
    for download in downloads {
        if let Ok(mut child) = download.child {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_file(&download.to);
    }
}
