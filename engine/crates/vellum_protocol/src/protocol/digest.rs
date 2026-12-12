//! A stable 64-bit digest of the views a seat was shown, for checks that rerun only when what a
//! play showed has changed (`vellum_cli specs-check --digests`).
//!
//! The serialization lives here rather than in its caller so that the generic `serde_json` code
//! for `PlayerView` is compiled once, in this crate, which the test profile builds at
//! `opt-level = 1`. Compiled in `vellum_cli` at `opt-level = 0`, it was about a fifth of the CPU
//! of a full `specs-check --digests` listing.

use std::io::Write;

use super::PlayerView;

/// FNV-1a, 64 bits: stable across runs and platforms, unlike std's hasher.
pub struct ViewDigest(u64);

impl Default for ViewDigest {
    fn default() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl ViewDigest {
    /// Adds raw bytes, such as the reason a play stopped.
    pub fn add(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }

    /// Adds the views' protocol JSON, the message the client reads.
    pub fn add_views(&mut self, views: &[PlayerView]) {
        // A view always serializes: it is the protocol message the client reads.
        let _ = serde_json::to_writer(&mut *self, views);
    }

    pub fn finish(&self) -> u64 {
        self.0
    }
}

impl Write for ViewDigest {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.add(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
