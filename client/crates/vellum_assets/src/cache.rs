//! The disk cache of compressed faces, which sits beside the scan cache (docs/vellum-3d.md, "Card
//! faces", "Preparation"). A face is filed by its picture's identity, its size, its format and
//! the encoder's version, so a hit is one file read and a change to the encoder makes every face
//! again.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use kit_base::atlas::FaceSize;

use crate::encode::{Format, Layer};

/// The first bytes of every cached face.
const MAGIC: &[u8; 8] = b"VELLUMF1";

/// Where one compressed face is filed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheKey<'a> {
    /// The picture's identity, a `MatchFace`'s `key`: its Scryfall id and side.
    pub image: &'a str,
    pub size: FaceSize,
    pub format: Format,
    /// The [`ENCODER_VERSION`](crate::ENCODER_VERSION) that made it.
    pub encoder: u32,
}

impl CacheKey<'_> {
    /// The face's file under the cache directory `dir`:
    /// `<dir>/v<encoder>/<format>/<size>/<image>.face`.
    #[must_use]
    pub fn file(&self, dir: &Path) -> PathBuf {
        let size = match self.size {
            FaceSize::Board => "board",
            FaceSize::Full => "full",
        };
        dir.join(format!("v{}", self.encoder))
            .join(self.format.name())
            .join(size)
            .join(format!("{}.face", self.image))
    }
}

/// The cached face filed under `file`, or `None` when there is none or it is not a whole face
/// in `format` (a file cut short, say): then the face is made again.
pub fn read(file: &Path, format: Format) -> Option<Layer> {
    let bytes = fs::read(file).ok()?;
    let layer = parse(&bytes).filter(|layer| layer.format == format)?;
    crate::cache_cap::touch(file);
    Some(layer)
}

/// Files `layer` under `file`, through a temporary file renamed into place, so that a reader
/// never sees half a face and two workers writing the same face both leave a whole one.
pub fn write(file: &Path, layer: &Layer) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut bytes = Vec::with_capacity(layer.bytes() + 64);
    bytes.extend_from_slice(MAGIC);
    bytes.push(layer.format.code());
    bytes.extend_from_slice(&layer.width.to_le_bytes());
    bytes.extend_from_slice(&layer.height.to_le_bytes());
    bytes.push(layer.levels.len() as u8);
    for level in &layer.levels {
        bytes.extend_from_slice(&(level.len() as u32).to_le_bytes());
        bytes.extend_from_slice(level);
    }
    // Named for the process and thread, so two writers never share a temporary file.
    let thread = format!("{:?}", std::thread::current().id());
    let thread: String = thread.chars().filter(char::is_ascii_digit).collect();
    let partial = file.with_extension(format!("part-{}-{thread}", std::process::id()));
    fs::write(&partial, &bytes)?;
    fs::rename(&partial, file).inspect_err(|_| {
        let _ = fs::remove_file(&partial);
    })
}

/// Removes from the face cache `dir` every folder of an encoder version other than
/// [`ENCODER_VERSION`](crate::ENCODER_VERSION), whose faces nothing reads again, and the
/// temporary files of `write` (extension `part-<pid>-<thread>`, or `partial`) that are older
/// than a day at `now` and that a crash left behind. Returns how many entries it removed.
pub fn remove_leftovers(dir: &Path, now: SystemTime) -> usize {
    if !fs::symlink_metadata(dir).is_ok_and(|metadata| metadata.is_dir()) {
        return 0;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let current = format!("v{}", crate::ENCODER_VERSION);
    let mut removed = 0;
    for entry in entries.flatten() {
        let (path, name) = (entry.path(), entry.file_name());
        let name = name.to_string_lossy();
        let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
        let is_version = name
            .strip_prefix('v')
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        if is_dir && is_version && *name != current {
            removed += usize::from(fs::remove_dir_all(&path).is_ok());
        } else if is_dir && is_version {
            removed += remove_old_temporaries(&path, now);
        }
    }
    removed
}

fn remove_old_temporaries(dir: &Path, now: SystemTime) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            removed += remove_old_temporaries(&path, now);
            continue;
        }
        let temporary = path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension == "partial" || extension.starts_with("part-"));
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|modified| {
                now.duration_since(modified)
                    .is_ok_and(|age| age >= vellum_art::LEFTOVER_AGE)
            });
        if temporary && old && fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

fn parse(bytes: &[u8]) -> Option<Layer> {
    let mut rest = bytes.strip_prefix(MAGIC)?;
    let mut take = |n: usize| -> Option<&[u8]> {
        let (head, tail) = rest.split_at_checked(n)?;
        rest = tail;
        Some(head)
    };
    let format = Format::from_code(take(1)?[0])?;
    let width = u32::from_le_bytes(take(4)?.try_into().ok()?);
    let height = u32::from_le_bytes(take(4)?.try_into().ok()?);
    let count = take(1)?[0];
    let mut levels = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let len = u32::from_le_bytes(take(4)?.try_into().ok()?);
        levels.push(take(len as usize)?.to_vec());
    }
    (rest.is_empty() && !levels.is_empty()).then_some(Layer {
        format,
        width,
        height,
        levels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn face_cache_cut_at_every_length_returns_none_and_ignores_partials() {
        let dir = std::env::temp_dir().join(format!(
            "vellum-face-cache-truncated-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("face.face");
        let layer = Layer {
            format: Format::Rgba8,
            width: 4,
            height: 4,
            levels: vec![vec![0xAB; 64], vec![0xCD; 16]],
        };
        write(&file, &layer).unwrap();
        let bytes = fs::read(&file).unwrap();

        for len in 0..bytes.len() {
            fs::write(&file, &bytes[..len]).unwrap();
            assert_eq!(read(&file, Format::Rgba8), None, "truncated at {len} bytes");
        }

        fs::write(&file, &bytes).unwrap();
        let partial = file.with_extension("part-1-1");
        fs::write(&partial, &bytes[..bytes.len() / 2]).unwrap();
        assert_eq!(read(&file, Format::Rgba8), Some(layer));
        assert!(partial.is_file());
        let _ = fs::remove_dir_all(&dir);
    }
}
