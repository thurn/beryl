//! Decoding a file's patch, `files/<sha256>.from-<base sha256>`: a zstd frame that the publisher
//! made with `zstd --patch-from=<base> <file>`, where the base is the file at the same path in a
//! version the channel served before (`put_patches` in `vellum_tools.publish.release`).
//!
//! The patch refers back to the base's bytes, so it is much smaller than the file's own
//! compressed copy: between two Windows releases five commits apart, the game library's patch
//! was 4.6 MB where its `.zst` copy was 25.4 MB. The updater tries a patch only when the running
//! version's manifest lists a file at the same path with another SHA-256 (the base) and that file
//! is whole in `update/store/`. The patch downloads, resumes and decodes like the `.zst` copy
//! ([`crate::compressed`]), and a patch that is missing, does not decode or decodes to bytes
//! other than the manifest's falls back to the `.zst` copy and then to the file itself.
//!
//! zstd's `--patch-from` uses the base as a raw content dictionary with no ID: the frame names no
//! dictionary, and its sequences may copy from the base as if it came before the file. The
//! decoder holds the base and the decoded file in memory until the frame ends (about 300 MB at
//! its peak for the 89 MB game library, for about half a second on a desktop).

use std::io::{self, Read};

use ruzstd::decoding::{BlockDecodingStrategy, Dictionary, FrameDecoder};

use crate::compressed::MAX_WINDOW;
use crate::manifest::{self, File as Listed};
use crate::paths::{Layout, MANIFEST};
use crate::updater::{PIECE, Poller};
use crate::verify::{MAX_MANIFEST_BYTES, is_sha256};

/// A file in the store that a patch of a newer file at the same path is made from.
pub(crate) struct Base {
    pub(crate) sha256: String,
    pub(crate) size: u64,
}

/// The base of a patch of `file`: the file the running version lists at the same path, when it
/// differs from `file` and the store holds it whole. `None` when there is none, so the updater
/// asks for no patch.
pub(crate) fn base(poller: &Poller, file: &Listed) -> Option<Base> {
    let layout = &poller.config.layout;
    let rel = Layout::version_rel(&poller.config.sha, MANIFEST);
    let bytes = layout.read_confined_capped(&rel, MAX_MANIFEST_BYTES).ok()?;
    // The decoded file is checked against the newer, verified manifest, so a running manifest
    // that names the wrong base costs only the patch's download.
    let running = manifest::parse(&bytes).ok()?;
    let old = running
        .files
        .into_iter()
        .find(|old| old.path == file.path && old.sha256 != file.sha256)?;
    if !is_sha256(&old.sha256) || old.size == 0 {
        return None;
    }
    let meta = layout
        .metadata_confined(&Layout::stored_rel(&old.sha256))
        .ok()?;
    (meta.file_type().is_file() && meta.len() == old.size).then_some(Base {
        sha256: old.sha256,
        size: old.size,
    })
}

/// The ID the base is filed under in the decoder. The frame names no dictionary, so the decoder
/// is told to use this one.
const BASE_ID: u32 = 1;

/// A zstd dictionary header with no content, which `ruzstd` needs in order to build a
/// [`Dictionary`]: it has no constructor for a raw content dictionary, but it lets the content
/// and repeat offsets be replaced. The header is the magic number, an ID, entropy tables and the
/// repeat offsets 1, 4 and 8, the first 162 bytes of a dictionary that `zstd --train` made. The
/// tables are never used: a frame made with a raw content dictionary starts with zstd's default
/// tables and describes its own before it repeats one, as a frame with no dictionary does.
const HEADER: [u8; 162] = [
    0x37, 0xa4, 0x30, 0xec, 0xbb, 0xb9, 0x35, 0x5d, 0x2b, 0x10, 0xc0, 0x0a, 0xd2, 0x01, 0x33, 0x30,
    0x03, 0x33, 0x30, 0x03, 0x33, 0x00, 0xb5, 0x95, 0x2d, 0x5f, 0x27, 0xe9, 0xa4, 0x3b, 0xac, 0x7f,
    0x2b, 0xd9, 0xbf, 0x6c, 0x88, 0x4e, 0x32, 0x48, 0x28, 0x0e, 0xbc, 0xf5, 0x8d, 0xb8, 0xce, 0x61,
    0x24, 0x64, 0x0a, 0x03, 0x73, 0x70, 0x70, 0x38, 0x1c, 0x0e, 0x8d, 0xc3, 0xa4, 0x61, 0x32, 0x85,
    0xcf, 0xb9, 0x3b, 0x84, 0xa0, 0x0e, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02,
    0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x81, 0x40, 0x20, 0x10,
    0x08, 0x04, 0x02, 0x81, 0x40, 0x20, 0x10, 0x08, 0x04, 0x02, 0x81, 0x20, 0x88, 0x23, 0x22, 0x84,
    0x10, 0xe2, 0x03, 0x24, 0x21, 0x21, 0x21, 0x21, 0x21, 0x21, 0x21, 0x21, 0x21, 0x21, 0x21, 0x21,
    0x21, 0x21, 0x21, 0x21, 0x21, 0x21, 0x21, 0x21, 0x21, 0x21, 0x41, 0x42, 0x42, 0x22, 0x61, 0x64,
    0x53, 0x9b, 0x8e, 0x29, 0xe5, 0x03, 0x01, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x08, 0x00,
    0x00, 0x00,
];

/// A raw content dictionary of `content`, filed under [`BASE_ID`].
fn dictionary(content: Vec<u8>) -> Result<Dictionary, String> {
    let mut dictionary = Dictionary::decode_dict(&HEADER).map_err(|error| error.to_string())?;
    dictionary.id = BASE_ID;
    dictionary.dict_content = content;
    // The repeat offsets a frame starts with when its dictionary has none of its own
    // (RFC 8878, section 3.1.2.5).
    dictionary.offset_hist = [1, 4, 8];
    Ok(dictionary)
}

/// The largest window a patch of `file` from `base` may ask the decoder to hold. The publisher
/// sets the window to the smallest power of two above both files' sizes, so that the base stays
/// in reach for the whole file, which is less than twice the larger size.
fn max_window(base: &Base, file: &Listed) -> u64 {
    base.size.max(file.size).saturating_mul(2).max(MAX_WINDOW)
}

/// Reads the decoded file out of a patch read from `source`.
pub(crate) struct Patched<R> {
    decoder: FrameDecoder,
    source: R,
}

/// Starts decoding the patch of `file` from `base` read from `source`, after reading the base
/// from the store and the frame's header.
///
/// # Errors
///
/// When the base cannot be read or has changed size, or the frame's header is not one of a
/// patch whose window fits [`max_window`]. The caller falls back to the `.zst` copy.
pub(crate) fn open<R: Read>(
    layout: &Layout,
    base: &Base,
    file: &Listed,
    mut source: R,
) -> Result<Patched<R>, String> {
    let old = layout
        .read_confined(&Layout::stored_rel(&base.sha256))
        .map_err(|error| format!("reading the base {}: {error}", base.sha256))?;
    if old.len() as u64 != base.size {
        return Err(format!("the base {} changed size", base.sha256));
    }
    let mut decoder = FrameDecoder::new();
    decoder.set_max_window_size(max_window(base, file));
    let problem = |error: ruzstd::decoding::errors::FrameDecoderError| error.to_string();
    decoder.add_dict(dictionary(old)?).map_err(problem)?;
    decoder.reset(&mut source).map_err(problem)?;
    decoder.force_dict(BASE_ID).map_err(problem)?;
    // The decoder copied the base into its buffers; replacing the filed dictionary with an empty
    // one frees the other copy.
    decoder.add_dict(dictionary(Vec::new())?).map_err(problem)?;
    Ok(Patched { decoder, source })
}

impl<R: Read> Read for Patched<R> {
    fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
        loop {
            // Until the frame ends, the decoder keeps a window's worth of decoded bytes, which
            // covers the whole file, so the first bytes come out once every block is decoded.
            let read = self.decoder.read(target)?;
            if read > 0 || self.decoder.is_finished() {
                return Ok(read);
            }
            self.decoder
                .decode_blocks(&mut self.source, BlockDecodingStrategy::UptoBytes(PIECE))
                .map_err(io::Error::other)?;
        }
    }
}
