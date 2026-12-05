//! The storage for frozen manual-table saves. The CLI supplies the original save bytes and
//! the JSON of the final table. The corpus tests open those bytes with the normal table reader.

use std::fs;
use std::io::Write;
use std::path::Path;

use flate2::Compression;
use flate2::write::GzEncoder;
use tempfile::NamedTempFile;

/// Adds a manual-table save and its end fingerprint without replacing either file in a
/// previously frozen pair.
pub fn freeze(dir: &Path, name: &str, bytes: &[u8], ending: &str) -> Result<(), String> {
    let save_path = dir.join(format!("{name}.json.gz"));
    let end_path = dir.join(format!("{name}.end.json"));
    let failed = |path: &Path, e: &dyn std::fmt::Display| format!("{}: {e}", path.display());

    fs::create_dir_all(dir).map_err(|e| failed(dir, &e))?;
    let mut save_file = NamedTempFile::new_in(dir).map_err(|e| failed(dir, &e))?;
    let mut end_file = NamedTempFile::new_in(dir).map_err(|e| failed(dir, &e))?;
    let mut gz = GzEncoder::new(save_file.as_file_mut(), Compression::best());
    gz.write_all(bytes)
        .and_then(|()| gz.finish().map(|_| ()))
        .map_err(|e| failed(&save_path, &e))?;
    writeln!(end_file, "{ending}").map_err(|e| failed(&end_path, &e))?;
    // Reserve the name with the fingerprint. A second freeze of the same name fails here.
    end_file
        .persist_noclobber(&end_path)
        .map_err(|e| failed(&end_path, &e.error))?;
    if let Err(e) = save_file.persist_noclobber(&save_path) {
        let error = failed(&save_path, &e.error);
        return Err(match fs::remove_file(&end_path) {
            Ok(()) => error,
            Err(cleanup) => format!(
                "{error}; also could not remove {}",
                failed(&end_path, &cleanup)
            ),
        });
    }
    Ok(())
}
