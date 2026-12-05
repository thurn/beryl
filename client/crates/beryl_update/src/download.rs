//! Downloading one file of a version into the store: into `staging/<sha256>.part`, resuming
//! what an earlier try left there, then checked and renamed into `store/<sha256>`.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::fetch::Request;
use crate::manifest::File as Listed;
use crate::updater::{FIRST_RETRY, MAX_RETRY, PIECE, PLAYING_PAUSE, Poller};

/// How a download ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Got {
    /// The file is in the store.
    Stored,
    /// Its size or hash differs from the manifest; the partial file was deleted.
    Mismatch(String),
    /// The updater was closed; the partial file stays for a later try to resume.
    Stopped,
}

/// How one try ended, when it did not fail for a reason that may pass.
pub(crate) enum Try {
    Done,
    Mismatch(String),
    Stopped,
}

/// Downloads `file` into the store, trying again after a failure that may pass (the network, a
/// server error, a body cut short) with a delay that rises from [`FIRST_RETRY`] to
/// [`MAX_RETRY`], until it is stored, proves wrong, or the updater stops.
pub(crate) fn download(poller: &Poller, file: &Listed) -> Got {
    let mut delay = FIRST_RETRY;
    loop {
        match try_once(poller, file, false) {
            Ok(Try::Done) => return Got::Stored,
            Ok(Try::Mismatch(why)) => return Got::Mismatch(why),
            Ok(Try::Stopped) => return Got::Stopped,
            Err(_) => {
                poller.clock.wait(&poller.shared, delay);
                delay = (delay * 2).min(MAX_RETRY);
            }
        }
    }
}

/// One try: requests what is missing of the partial file, appends it piece by piece, and
/// checks and stores the file once it is whole.
pub(crate) fn try_once(poller: &Poller, file: &Listed, optional: bool) -> Result<Try, String> {
    if poller.shared.interrupted(optional) {
        return Ok(Try::Stopped);
    }
    let layout = &poller.config.layout;
    let part = layout.partial(&file.sha256);
    fs::create_dir_all(layout.staging()).map_err(|error| error.to_string())?;
    let mut have = fs::metadata(&part).map_or(0, |meta| meta.len());
    if have > file.size {
        remove(&part)?;
        have = 0;
    }
    if file.size == 0 && !part.is_file() {
        File::create(&part).map_err(|error| error.to_string())?;
    }
    if have < file.size {
        let url = format!("{}/files/{}", poller.config.origin, file.sha256);
        let request = Request {
            url: &url,
            etag: None,
            from: have,
        };
        let response = poller
            .http
            .get(&request)
            .map_err(|error| format!("{url}: {error}"))?;
        let mut out = match response.status {
            206 if have > 0 => OpenOptions::new().append(true).open(&part),
            200 => {
                have = 0;
                File::create(&part)
            }
            // The range is past the end of the server's file: start again.
            416 => {
                remove(&part)?;
                return Err(format!("{url}: range {have}- refused"));
            }
            status => return Err(format!("{url}: HTTP {status}")),
        }
        .map_err(|error| error.to_string())?;
        let mut body = response.body;
        let mut piece = vec![0; PIECE];
        loop {
            let read = fill(&mut body, &mut piece).map_err(|error| format!("{url}: {error}"))?;
            if have + read as u64 > file.size {
                drop(out);
                remove(&part)?;
                return Ok(Try::Mismatch(format!(
                    "{} is longer than {} bytes",
                    file.path, file.size
                )));
            }
            out.write_all(&piece[..read])
                .map_err(|error| error.to_string())?;
            have += read as u64;
            if read < PIECE {
                break;
            }
            if poller.shared.interrupted(optional) {
                return Ok(Try::Stopped);
            }
            if poller.shared.playing() {
                poller.clock.wait(&poller.shared, PLAYING_PAUSE);
            }
        }
        out.sync_all().map_err(|error| error.to_string())?;
        if have < file.size {
            return Err(format!("{url}: cut short at {have} of {} bytes", file.size));
        }
    }
    let hash = hash(&part).map_err(|error| error.to_string())?;
    if hash != file.sha256 {
        remove(&part)?;
        return Ok(Try::Mismatch(format!(
            "{} has SHA-256 {hash}, not {}",
            file.path, file.sha256
        )));
    }
    fs::create_dir_all(layout.store()).map_err(|error| error.to_string())?;
    fs::rename(&part, layout.stored(&file.sha256)).map_err(|error| error.to_string())?;
    Ok(Try::Done)
}

/// Reads from `body` until `piece` is full or the body ends, and returns how much was read.
fn fill(body: &mut dyn Read, piece: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < piece.len() {
        match body.read(&mut piece[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            // What arrived before the error is kept: the caller writes it, finds the file cut
            // short, and the next try resumes after it.
            Err(_) if filled > 0 => break,
            Err(error) => return Err(error),
        }
    }
    Ok(filled)
}

/// The SHA-256 of the file at `path`, in lowercase hex.
pub(crate) fn hash(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; PIECE];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex(&hasher.finalize()))
}

/// The SHA-256 of `bytes`, in lowercase hex.
pub(crate) fn hash_bytes(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// `bytes` in lowercase hex.
pub(crate) fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(char::from(DIGITS[usize::from(byte >> 4)]));
        text.push(char::from(DIGITS[usize::from(byte & 0xf)]));
    }
    text
}

/// Deletes the file at `path`, which may already be gone.
fn remove(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.to_string()),
        _ => Ok(()),
    }
}
