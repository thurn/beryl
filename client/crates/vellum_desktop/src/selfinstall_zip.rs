//! Minimal stored-only ZIP32 reader for the Windows self-installer archive.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use sha2::{Digest, Sha256};

use super::{Trailer, read_u16_le, read_u32_le};

/// Largest ZIP archive comment size permitted by ZIP32.
const MAX_ZIP_COMMENT: u64 = 65_535;

/// Fixed size of the ZIP End of Central Directory record.
const EOCD_MIN_LEN: u64 = 22;

/// Streaming buffer size when extracting and hashing archive entries.
const COPY_BUFFER_LEN: usize = 64 << 10;

/// Parsed stored-only ZIP32 directory.
pub(crate) struct StoredZip {
    pub comment: String,
    pub entries: Vec<ZipEntry>,
}

/// One stored file entry in a ZIP32 archive.
pub(crate) struct ZipEntry {
    pub name: String,
    pub local_header_offset: u64,
    pub size: u64,
}

/// Reads the ZIP32 central directory and comment from `[trailer.offset, trailer.offset + trailer.len)`.
pub(crate) fn read_stored_zip<R: Read + Seek>(
    reader: &mut R,
    trailer: Trailer,
) -> Result<StoredZip, String> {
    if trailer.len < EOCD_MIN_LEN {
        return Err("installer archive is too small to be a ZIP file".to_owned());
    }
    let search_len = usize::try_from(trailer.len.min(EOCD_MIN_LEN + MAX_ZIP_COMMENT))
        .unwrap_or((EOCD_MIN_LEN + MAX_ZIP_COMMENT) as usize);
    let search_start = trailer.offset + trailer.len - search_len as u64;
    reader
        .seek(SeekFrom::Start(search_start))
        .map_err(|error| format!("could not seek to ZIP end record: {error}"))?;
    let mut tail = vec![0u8; search_len];
    reader
        .read_exact(&mut tail)
        .map_err(|error| format!("could not read ZIP end record: {error}"))?;

    let eocd_pos = find_eocd(&tail).ok_or("ZIP End of Central Directory record not found")?;
    let eocd = &tail[eocd_pos..];
    let disk_number = read_u16_le(&eocd[4..6]);
    let cd_disk = read_u16_le(&eocd[6..8]);
    let disk_entries = read_u16_le(&eocd[8..10]);
    let total_entries = read_u16_le(&eocd[10..12]);
    let cd_size = read_u32_le(&eocd[12..16]);
    let cd_offset = read_u32_le(&eocd[16..20]);
    let comment_len = usize::from(read_u16_le(&eocd[20..22]));

    if disk_number != 0 || cd_disk != 0 || disk_entries != total_entries {
        return Err("multi-disk ZIP archives are not supported".to_owned());
    }
    if total_entries == u16::MAX || cd_size == u32::MAX || cd_offset == u32::MAX {
        return Err("ZIP64 archives are not supported".to_owned());
    }
    let comment = std::str::from_utf8(&eocd[22..22 + comment_len])
        .map_err(|error| format!("ZIP comment is not valid UTF-8: {error}"))?
        .to_owned();

    let cd_end = u64::from(cd_offset)
        .checked_add(u64::from(cd_size))
        .ok_or("ZIP central directory range overflowed")?;
    if cd_end > trailer.len {
        return Err("ZIP central directory extends past end of archive".to_owned());
    }

    reader
        .seek(SeekFrom::Start(trailer.offset + u64::from(cd_offset)))
        .map_err(|error| format!("could not seek to ZIP central directory: {error}"))?;
    let mut cd = vec![0u8; cd_size as usize];
    reader
        .read_exact(&mut cd)
        .map_err(|error| format!("could not read ZIP central directory: {error}"))?;

    let mut entries = Vec::with_capacity(usize::from(total_entries));
    let mut pos = 0usize;
    for _ in 0..total_entries {
        if pos + 46 > cd.len() {
            return Err("ZIP central directory entry is truncated".to_owned());
        }
        let header = &cd[pos..pos + 46];
        if read_u32_le(&header[0..4]) != 0x0201_4b50 {
            return Err("invalid ZIP central directory entry signature".to_owned());
        }
        let method = read_u16_le(&header[10..12]);
        if method != 0 {
            return Err(format!(
                "installer archive entry uses unsupported compression method {method} (must be stored)"
            ));
        }
        let compressed_size = u64::from(read_u32_le(&header[20..24]));
        let uncompressed_size = u64::from(read_u32_le(&header[24..28]));
        if compressed_size != uncompressed_size {
            return Err(
                "stored ZIP entry has mismatched compressed and uncompressed sizes".to_owned(),
            );
        }
        let name_len = usize::from(read_u16_le(&header[28..30]));
        let extra_len = usize::from(read_u16_le(&header[30..32]));
        let entry_comment_len = usize::from(read_u16_le(&header[32..34]));
        let local_header_offset = u64::from(read_u32_le(&header[42..46]));

        let name_start = pos + 46;
        let name_end = name_start + name_len;
        let next_pos = name_end + extra_len + entry_comment_len;
        if next_pos > cd.len() {
            return Err("ZIP central directory variable fields are truncated".to_owned());
        }
        let name = std::str::from_utf8(&cd[name_start..name_end])
            .map_err(|error| format!("ZIP entry name is not valid UTF-8: {error}"))?
            .to_owned();
        entries.push(ZipEntry {
            name,
            local_header_offset,
            size: uncompressed_size,
        });
        pos = next_pos;
    }

    Ok(StoredZip { comment, entries })
}

/// Locates the ZIP32 EOCD signature whose declared comment length reaches the end of `tail`.
fn find_eocd(tail: &[u8]) -> Option<usize> {
    let min = EOCD_MIN_LEN as usize;
    if tail.len() < min {
        return None;
    }
    for pos in (0..=tail.len() - min).rev() {
        if read_u32_le(&tail[pos..pos + 4]) == 0x0605_4b50 {
            let comment_len = usize::from(read_u16_le(&tail[pos + 20..pos + 22]));
            if pos + min + comment_len == tail.len() {
                return Some(pos);
            }
        }
    }
    None
}

/// Locates the start of a stored entry's payload after validating its local file header.
fn locate_entry_data<R: Read + Seek>(
    reader: &mut R,
    trailer: Trailer,
    entry: &ZipEntry,
) -> Result<u64, String> {
    let local_end = entry
        .local_header_offset
        .checked_add(30)
        .ok_or("ZIP local header offset overflowed")?;
    if local_end > trailer.len {
        return Err(format!(
            "local header for {:?} extends past end of archive",
            entry.name
        ));
    }
    reader
        .seek(SeekFrom::Start(trailer.offset + entry.local_header_offset))
        .map_err(|error| {
            format!(
                "could not seek to local header for {:?}: {error}",
                entry.name
            )
        })?;
    let mut header = [0u8; 30];
    reader
        .read_exact(&mut header)
        .map_err(|error| format!("could not read local header for {:?}: {error}", entry.name))?;
    if read_u32_le(&header[0..4]) != 0x0403_4b50 {
        return Err(format!(
            "invalid local file header signature for {:?}",
            entry.name
        ));
    }
    let method = read_u16_le(&header[8..10]);
    if method != 0 {
        return Err(format!(
            "local header for {:?} uses unsupported compression method {method}",
            entry.name
        ));
    }
    let name_len = u64::from(read_u16_le(&header[26..28]));
    let extra_len = u64::from(read_u16_le(&header[28..30]));
    let data_rel = local_end
        .checked_add(name_len)
        .and_then(|v| v.checked_add(extra_len))
        .ok_or("ZIP local data offset overflowed")?;
    let data_end = data_rel
        .checked_add(entry.size)
        .ok_or("ZIP entry data range overflowed")?;
    if data_end > trailer.len {
        return Err(format!(
            "data for {:?} extends past end of archive",
            entry.name
        ));
    }
    Ok(trailer.offset + data_rel)
}

/// Reads an archive entry completely into memory (used for `seed/manifest.json`).
pub(crate) fn read_entry_bytes<R: Read + Seek>(
    reader: &mut R,
    trailer: Trailer,
    entry: &ZipEntry,
) -> Result<Vec<u8>, String> {
    let data_offset = locate_entry_data(reader, trailer, entry)?;
    reader
        .seek(SeekFrom::Start(data_offset))
        .map_err(|error| format!("could not seek to {:?}: {error}", entry.name))?;
    let len = usize::try_from(entry.size).map_err(|_| format!("{:?} is too large", entry.name))?;
    let mut bytes = vec![0u8; len];
    reader
        .read_exact(&mut bytes)
        .map_err(|error| format!("could not read {:?}: {error}", entry.name))?;
    Ok(bytes)
}

/// Streams a stored entry to `dest` and returns its lowercase hex SHA-256 digest.
pub(crate) fn extract_entry<R: Read + Seek>(
    reader: &mut R,
    trailer: Trailer,
    entry: &ZipEntry,
    dest: &Path,
) -> Result<String, String> {
    let data_offset = locate_entry_data(reader, trailer, entry)?;
    reader
        .seek(SeekFrom::Start(data_offset))
        .map_err(|error| format!("could not seek to {:?}: {error}", entry.name))?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            format!(
                "could not create staging subfolder {}: {error}",
                parent.display()
            )
        })?;
    }
    let mut out = File::create(dest)
        .map_err(|error| format!("could not create {}: {error}", dest.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; COPY_BUFFER_LEN];
    let mut remaining = entry.size;
    while remaining > 0 {
        let to_read = usize::try_from(remaining.min(buf.len() as u64)).unwrap_or(buf.len());
        reader
            .read_exact(&mut buf[..to_read])
            .map_err(|error| format!("could not read {:?}: {error}", entry.name))?;
        hasher.update(&buf[..to_read]);
        out.write_all(&buf[..to_read])
            .map_err(|error| format!("could not write {}: {error}", dest.display()))?;
        remaining -= to_read as u64;
    }
    out.flush()
        .map_err(|error| format!("could not flush {}: {error}", dest.display()))?;
    Ok(hex_lower(&hasher.finalize()))
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}
