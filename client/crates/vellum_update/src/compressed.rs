//! Downloading a file's zstd-compressed copy, `files/<sha256>.zst`, which the publisher uploads
//! beside the file when it is at least 5% smaller (`put_file` in `vellum_tools.publish.release`).
//! The game library compresses from about 97 MB to about 26 MB, and the card store from 25 MB to
//! 3 MB.
//!
//! The copy downloads into `staging/<sha256>.zst.part`, resuming what an earlier try left there,
//! and then decodes into `staging/<sha256>.part`, where [`crate::download`] checks and stores it
//! as if the file itself had been downloaded. The manifest does not list the copy, so installed
//! builds from before this module keep downloading the files themselves. A missing copy, one that
//! does not decode, or one that decodes to bytes other than the manifest's leaves nothing behind,
//! and the caller downloads the file itself.

use std::io::{self, BufReader, Read, Write};
use std::path::Path;

use ruzstd::decoding::StreamingDecoder;
use sha2::{Digest, Sha256};

use crate::download::Try;
use crate::fetch::Request;
use crate::manifest::File as Listed;
use crate::paths::Layout;
use crate::updater::{PIECE, PLAYING_PAUSE, Poller, report};
use crate::verify::hex;

/// The largest zstd window the decoder accepts, which is the publisher's window (`window_log`
/// 23), so that a bad copy cannot make the game allocate more than this to decode it.
const MAX_WINDOW: u64 = 8 << 20;

/// How fetching the compressed copy ended.
pub(crate) enum Fetched {
    /// The copy decoded into `staging/<sha256>.part` with the manifest's size and SHA-256.
    Ready,
    /// There is no usable copy; the caller downloads the file itself.
    Absent,
    /// The try ended as the download of the file itself would have.
    Early(Try),
}

/// Downloads the compressed copy of `file` and decodes it into the file's partial download.
///
/// # Errors
///
/// A failure that may pass (the network, a server error, a body cut short), after which the
/// next try resumes the copy.
pub(crate) fn fetch(poller: &Poller, file: &Listed, optional: bool) -> Result<Fetched, String> {
    let layout = &poller.config.layout;
    let copy_rel = Layout::compressed_partial_rel(&file.sha256);
    let mut have = match layout.metadata_confined(&copy_rel) {
        Ok(meta) if meta.file_type().is_file() => meta.len(),
        Ok(_) => {
            return Ok(Fetched::Early(Try::Failed(format!(
                "{} is not a regular file",
                copy_rel.display()
            ))));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
        Err(error) => return Ok(Fetched::Early(Try::Failed(error.to_string()))),
    };
    // A copy is smaller than its file, or the publisher would not have uploaded it.
    if have >= file.size {
        discard(layout, &copy_rel);
        have = 0;
    }
    let url = format!("{}/files/{}.zst", poller.config.origin, file.sha256);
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
        206 if have > 0 => match layout.open_write_confined(&copy_rel, true) {
            Ok(out) => out,
            Err(error) => return Ok(Fetched::Early(Try::Failed(error.to_string()))),
        },
        200 => {
            have = 0;
            match layout.open_write_confined(&copy_rel, false) {
                Ok(out) => out,
                Err(error) => return Ok(Fetched::Early(Try::Failed(error.to_string()))),
            }
        }
        // The copy is already whole: an earlier try stopped while decoding it.
        416 if have > 0 => return Ok(decode(poller, file, &copy_rel, optional)),
        // No copy: the file did not compress, or it was published before copies existed.
        403 | 404 => {
            discard(layout, &copy_rel);
            return Ok(Fetched::Absent);
        }
        status => return Err(format!("{url}: HTTP {status}")),
    };
    let mut body = response.body;
    let mut piece = vec![0; PIECE];
    loop {
        let (read, error) = fill(&mut body, &mut piece);
        if have + read as u64 >= file.size {
            drop(out);
            discard(layout, &copy_rel);
            let why = format!(
                "the copy is not smaller than the file's {} bytes",
                file.size
            );
            report::unusable_copy(poller.config.report, &file.path, &why);
            return Ok(Fetched::Absent);
        }
        if let Err(error) = out.write_all(&piece[..read]) {
            return Ok(Fetched::Early(Try::Failed(error.to_string())));
        }
        have += read as u64;
        if let Some(error) = error {
            // What arrived is kept, and the next try resumes after it.
            let _ = out.sync_all();
            return Err(format!("{url}: {error}"));
        }
        if read < PIECE {
            break;
        }
        if poller.shared.interrupted(optional) {
            return Ok(Fetched::Early(Try::Stopped));
        }
        if poller.shared.playing() {
            poller.clock.wait(&poller.shared, PLAYING_PAUSE);
        }
    }
    if let Err(error) = out.sync_all() {
        return Ok(Fetched::Early(Try::Failed(error.to_string())));
    }
    drop(out);
    Ok(decode(poller, file, &copy_rel, optional))
}

/// Deletes the compressed copy's partial download of `sha256`, which a try that resumes the file
/// itself no longer needs.
pub(crate) fn discard_partial(layout: &Layout, sha256: &str) {
    discard(layout, &Layout::compressed_partial_rel(sha256));
}

fn discard(layout: &Layout, rel: &Path) {
    // A file that is not there is already discarded, and any other error leaves a file that the
    // next try truncates or replaces.
    let _ = layout.remove_file_confined(rel);
}

/// How decoding the copy ended.
enum Decoded {
    Matches,
    /// The copy is not a zstd frame of the file; the message says how.
    Wrong(String),
    /// Writing the decoded bytes failed.
    Local(io::Error),
    Stopped,
}

/// Decodes the whole copy at `copy_rel` into the file's partial download, piece by piece with the
/// same pause while a game is in progress as a download, and deletes the copy once it decoded.
fn decode(poller: &Poller, file: &Listed, copy_rel: &Path, optional: bool) -> Fetched {
    let layout = &poller.config.layout;
    let part_rel = Layout::partial_rel(&file.sha256);
    let source = match layout.open_read_confined(copy_rel) {
        Ok(source) => source,
        Err(error) => return Fetched::Early(Try::Failed(error.to_string())),
    };
    let mut out = match layout.open_write_confined(&part_rel, false) {
        Ok(out) => out,
        Err(error) => return Fetched::Early(Try::Failed(error.to_string())),
    };
    let decoded =
        match StreamingDecoder::new_with_max_window_size(BufReader::new(source), MAX_WINDOW) {
            Ok(mut decoder) => write_decoded(poller, file, &mut decoder, &mut out, optional),
            Err(error) => Decoded::Wrong(error.to_string()),
        };
    drop(out);
    match decoded {
        Decoded::Matches => {
            discard(layout, copy_rel);
            Fetched::Ready
        }
        Decoded::Wrong(why) => {
            discard(layout, &part_rel);
            discard(layout, copy_rel);
            report::unusable_copy(poller.config.report, &file.path, &why);
            Fetched::Absent
        }
        Decoded::Local(error) => {
            discard(layout, &part_rel);
            Fetched::Early(Try::Failed(error.to_string()))
        }
        // The copy stays whole, so the next try decodes it again rather than resuming the file.
        Decoded::Stopped => {
            discard(layout, &part_rel);
            Fetched::Early(Try::Stopped)
        }
    }
}

fn write_decoded(
    poller: &Poller,
    file: &Listed,
    decoder: &mut dyn Read,
    out: &mut std::fs::File,
    optional: bool,
) -> Decoded {
    let mut hasher = Sha256::new();
    let mut written = 0u64;
    let mut piece = vec![0; PIECE];
    loop {
        let read = match decoder.read(&mut piece) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Decoded::Wrong(error.to_string()),
        };
        written += read as u64;
        if written > file.size {
            return Decoded::Wrong(format!("decodes to more than {} bytes", file.size));
        }
        hasher.update(&piece[..read]);
        if let Err(error) = out.write_all(&piece[..read]) {
            return Decoded::Local(error);
        }
        if poller.shared.interrupted(optional) {
            return Decoded::Stopped;
        }
        if poller.shared.playing() {
            poller.clock.wait(&poller.shared, PLAYING_PAUSE);
        }
    }
    let hash = hex(&hasher.finalize());
    if written != file.size || hash != file.sha256 {
        return Decoded::Wrong(format!(
            "decodes to size {written} and SHA-256 {hash}, not {} / {}",
            file.size, file.sha256
        ));
    }
    match out.sync_all() {
        Ok(()) => Decoded::Matches,
        Err(error) => Decoded::Local(error),
    }
}

/// Reads from `body` until `piece` is full, the body ends, or a read fails, and returns how much
/// was read and the error that stopped it, if one did.
fn fill(body: &mut dyn Read, piece: &mut [u8]) -> (usize, Option<io::Error>) {
    let mut filled = 0;
    while filled < piece.len() {
        match body.read(&mut piece[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return (filled, Some(error)),
        }
    }
    (filled, None)
}
