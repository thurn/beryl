//! Downloading one file of a version into the store: into `staging/<sha256>.part`, resuming
//! what an earlier try left there, then checked, renamed into `store/<sha256>`, and verified in
//! its final store path. A try that starts the file afresh first fetches its patch from the
//! running version's file at the same path ([`crate::patch`]), then its compressed copy
//! ([`crate::compressed`]), and downloads the file itself only when neither is usable.

use std::io::{self, Read, Write};
use std::path::Path;
use std::time::Instant;

use crate::compressed::{self, Fetched, Form};
use crate::fetch::Request;
use crate::manifest::File as Listed;
use crate::patch;
use crate::paths::Layout;
use crate::updater::{FIRST_RETRY, MAX_RETRY, Outcome, PIECE, PLAYING_PAUSE, Poller, report};
pub(crate) use crate::verify::{hash_bytes, hash_confined, hash_open, verify_confined};

/// How a download ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Got {
    /// The file is in the store and verified at its final store path.
    Stored,
    /// Its size or hash differs from the manifest; the partial file was deleted.
    Mismatch(String),
    /// A non-transient local filesystem or confinement error stopped the download.
    Failed(String),
    /// The updater was closed; the partial file stays for a later try to resume.
    Stopped,
}

/// How one try ended, when it did not fail for a transient reason that may pass.
pub(crate) enum Try {
    Done,
    Mismatch(String),
    Failed(String),
    Stopped,
}

/// Puts every file of `base`, the base group of version `sha`, into the store, downloading
/// those that are not there or fail their check, and reports the version's size and how long
/// its download took. A file that proves wrong removes every file this call stored, so a version
/// with one bad file leaves nothing of itself behind.
pub(crate) fn store_base(poller: &Poller, sha: &str, base: &[&Listed]) -> Result<(), Outcome> {
    let layout = &poller.config.layout;
    report::found(poller.config.report, sha, base);
    let started = Instant::now();
    let mut fetched_bytes = 0;
    let mut stored = Vec::new();
    for file in base {
        let stored_rel = Layout::stored_rel(&file.sha256);
        match verify_confined(layout, &stored_rel, file.size, &file.sha256) {
            Ok(true) => continue,
            Ok(false) => {
                if let Err(error) = layout.remove_file_confined(&stored_rel) {
                    return Err(Outcome::Failed(format!(
                        "removing corrupt store entry for {}: {error}",
                        file.path
                    )));
                }
            }
            Err(error) => {
                return Err(Outcome::Failed(format!(
                    "checking store entry for {}: {error}",
                    file.path
                )));
            }
        }
        match download(poller, file) {
            Got::Stored => {
                stored.push(file.sha256.as_str());
                fetched_bytes += file.size;
            }
            Got::Mismatch(why) => {
                for sha256 in stored {
                    let _ = layout.remove_file_confined(&Layout::stored_rel(sha256));
                }
                return Err(Outcome::Mismatch(why));
            }
            Got::Failed(why) => return Err(Outcome::Failed(why)),
            Got::Stopped => return Err(Outcome::Stopped),
        }
    }
    let took = started.elapsed();
    report::downloaded(poller.config.report, sha, stored.len(), fetched_bytes, took);
    Ok(())
}

/// Downloads `file` into the store, trying again after a failure that may pass (the network, a
/// server error, a body cut short) with a delay that rises from [`FIRST_RETRY`] to
/// [`MAX_RETRY`], until it is stored, proves wrong, hits a local filesystem error, or the
/// updater stops.
pub(crate) fn download(poller: &Poller, file: &Listed) -> Got {
    let mut delay = FIRST_RETRY;
    loop {
        match try_once(poller, file, false) {
            Ok(Try::Done) => return Got::Stored,
            Ok(Try::Mismatch(why)) => return Got::Mismatch(why),
            Ok(Try::Failed(why)) => return Got::Failed(why),
            Ok(Try::Stopped) => return Got::Stopped,
            Err(why) => {
                report::retry(poller.config.report, &file.path, &why, delay);
                poller.clock.wait(&poller.shared, delay);
                delay = (delay * 2).min(MAX_RETRY);
            }
        }
    }
}

/// One try: requests what is missing of the partial file (the whole patch or compressed copy,
/// when there is no partial file and the server has one), appends it piece by piece, checks it, renames
/// it into the store, and verifies size and SHA-256 in the final store path.
pub(crate) fn try_once(poller: &Poller, file: &Listed, optional: bool) -> Result<Try, String> {
    if poller.shared.interrupted(optional) {
        return Ok(Try::Stopped);
    }
    let layout = &poller.config.layout;
    let part_rel = Layout::partial_rel(&file.sha256);
    let stored_rel = Layout::stored_rel(&file.sha256);
    if let Err(error) = layout.ensure_dir_confined(Path::new("staging")) {
        return Ok(Try::Failed(error.to_string()));
    }
    let (mut have, mut exists) = match layout.metadata_confined(&part_rel) {
        Ok(meta) if meta.file_type().is_file() => (meta.len(), true),
        Ok(_) => {
            return Ok(Try::Failed(format!(
                "{} is not a regular file",
                part_rel.display()
            )));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => (0, false),
        Err(error) => return Ok(Try::Failed(error.to_string())),
    };
    if have > file.size {
        if let Err(error) = layout.remove_file_confined(&part_rel) {
            return Ok(Try::Failed(error.to_string()));
        }
        have = 0;
        exists = false;
    }
    let base = patch::base(poller, file);
    let forms = base.iter().map(Form::Patch).chain([Form::Copy]);
    if exists {
        for form in forms {
            compressed::discard_partial(layout, &file.sha256, form);
        }
    } else if file.size > 0 {
        for form in forms {
            match compressed::fetch(poller, file, form, optional)? {
                Fetched::Ready => {
                    have = file.size;
                    break;
                }
                Fetched::Absent => {}
                Fetched::Early(early) => return Ok(early),
            }
        }
    }
    if file.size == 0
        && !exists
        && let Err(error) = layout.open_write_confined(&part_rel, false)
    {
        return Ok(Try::Failed(error.to_string()));
    }
    if have < file.size
        && let Some(early) = fetch_missing(poller, file, &part_rel, have, optional)?
    {
        return Ok(early);
    }
    let (actual_size, hash) = match hash_confined(layout, &part_rel) {
        Ok(result) => result,
        Err(error) => return Ok(Try::Failed(error.to_string())),
    };
    if actual_size != file.size || hash != file.sha256 {
        let _ = layout.remove_file_confined(&part_rel);
        return Ok(Try::Mismatch(format!(
            "{} has size {actual_size} and SHA-256 {hash}, not {} / {}",
            file.path, file.size, file.sha256
        )));
    }
    if let Err(error) = layout.ensure_dir_confined(Path::new("store")) {
        return Ok(Try::Failed(error.to_string()));
    }
    if let Err(error) = layout.rename_confined(&part_rel, &stored_rel) {
        return Ok(Try::Failed(error.to_string()));
    }
    match verify_confined(layout, &stored_rel, file.size, &file.sha256) {
        Ok(true) => Ok(Try::Done),
        Ok(false) => {
            let _ = layout.remove_file_confined(&stored_rel);
            Ok(Try::Failed(format!(
                "{} failed size or SHA-256 verification in store",
                file.path
            )))
        }
        Err(error) => Ok(Try::Failed(error.to_string())),
    }
}

/// Fetches the remaining bytes of `file` starting at `have` into `part_rel`, returning
/// `Ok(None)` when the full expected length has been written and synced.
fn fetch_missing(
    poller: &Poller,
    file: &Listed,
    part_rel: &Path,
    mut have: u64,
    optional: bool,
) -> Result<Option<Try>, String> {
    let layout = &poller.config.layout;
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
        206 if have > 0 => match layout.open_write_confined(part_rel, true) {
            Ok(file) => file,
            Err(error) => return Ok(Some(Try::Failed(error.to_string()))),
        },
        200 => {
            have = 0;
            match layout.open_write_confined(part_rel, false) {
                Ok(file) => file,
                Err(error) => return Ok(Some(Try::Failed(error.to_string()))),
            }
        }
        // The range is past the end of the server's file: start again.
        416 => {
            if let Err(error) = layout.remove_file_confined(part_rel) {
                return Ok(Some(Try::Failed(error.to_string())));
            }
            return Err(format!("{url}: range {have}- refused"));
        }
        status => return Err(format!("{url}: HTTP {status}")),
    };
    let mut body = response.body;
    let mut piece = vec![0; PIECE];
    loop {
        let read = fill(&mut body, &mut piece).map_err(|error| format!("{url}: {error}"))?;
        if have + read as u64 > file.size {
            drop(out);
            let _ = layout.remove_file_confined(part_rel);
            return Ok(Some(Try::Mismatch(format!(
                "{} is longer than {} bytes",
                file.path, file.size
            ))));
        }
        if let Err(error) = out.write_all(&piece[..read]) {
            return Ok(Some(Try::Failed(error.to_string())));
        }
        have += read as u64;
        if read < PIECE {
            break;
        }
        if poller.shared.interrupted(optional) {
            return Ok(Some(Try::Stopped));
        }
        if poller.shared.playing() {
            poller.clock.wait(&poller.shared, PLAYING_PAUSE);
        }
    }
    if let Err(error) = out.sync_all() {
        return Ok(Some(Try::Failed(error.to_string())));
    }
    if have < file.size {
        return Err(format!("{url}: cut short at {have} of {} bytes", file.size));
    }
    Ok(None)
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

/// Reads and verifies `rel` under `layout`, returning `Ok(Some(bytes))` when its size and
/// SHA-256 match, `Ok(None)` when it is missing or its size/hash differs, and `Err` on link or
/// reparse-point traversal or non-file I/O errors.
pub(crate) fn read_verified_confined(
    layout: &Layout,
    rel: &Path,
    expected_size: u64,
    expected_sha256: &str,
) -> io::Result<Option<Vec<u8>>> {
    let meta = match layout.metadata_confined(rel) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !meta.file_type().is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} is not a regular file", rel.display()),
        ));
    }
    if meta.len() != expected_size {
        return Ok(None);
    }
    let bytes = layout.read_confined(rel)?;
    Ok(
        (bytes.len() as u64 == expected_size && hash_bytes(&bytes) == expected_sha256)
            .then_some(bytes),
    )
}
