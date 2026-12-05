//! Recovery of cached scans that fail to decode.

use beryl_art::Fetch;

use super::{Download, Shared};

/// A scan Scryfall serves broken is not retried forever.
pub(super) fn retry_scan(shared: &Shared, scan: &str) -> Option<Download> {
    let mut retried = shared.retried_scans.lock().ok()?;
    if !retried.insert(scan.to_owned()) {
        return None;
    }
    if let Err(error) = shared.art.discard(scan) {
        eprintln!("beryl_assets: could not discard {scan}: {error}");
        return None;
    }
    match shared.art.request(scan) {
        Ok(Fetch::Queued(answer)) => Some(answer),
        _ => None,
    }
}

