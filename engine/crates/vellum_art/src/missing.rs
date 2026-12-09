//! The images Scryfall said it does not have (a 404 or 410), remembered for a week so that a
//! missing image is not asked for at every launch. They are kept in memory and in
//! `missing.json` in the cache's directory, an object from each image's path to the Unix time
//! of the answer: `{"/art_crop/front/0/a/0a1b….jpg": 1764547200}`.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::Image;
use crate::download::write_atomically;

/// How long a missing image is remembered, in seconds: a week.
pub(crate) const MISSING_FOR: u64 = 7 * 24 * 60 * 60;
const FILE: &str = "missing.json";

pub(crate) struct Missing {
    file: PathBuf,
    /// Each image's path, and the Unix time Scryfall said it has no such image.
    paths: HashMap<String, u64>,
}

pub(crate) fn lock(missing: &Mutex<Missing>) -> MutexGuard<'_, Missing> {
    missing.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Missing {
    /// The list kept in `dir`, without the entries a week old at `unix`. A file that cannot be
    /// read as the list is moved aside, as `missing.json.unreadable`, and the list starts
    /// empty.
    pub(crate) fn load(dir: &Path, unix: u64) -> Self {
        let file = dir.join(FILE);
        let paths = match fs::read_to_string(&file) {
            Ok(text) => parse(&text).unwrap_or_else(|| {
                let aside = dir.join(format!("{FILE}.unreadable"));
                eprintln!(
                    "vellum_art: {} is not a list of missing images; moved to {}",
                    file.display(),
                    aside.display()
                );
                if let Err(e) = fs::rename(&file, &aside) {
                    eprintln!("vellum_art: could not move {}: {e}", file.display());
                }
                HashMap::new()
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => HashMap::new(),
            Err(e) => {
                eprintln!("vellum_art: could not read {}: {e}", file.display());
                HashMap::new()
            }
        };
        let mut missing = Self { file, paths };
        missing.forget_expired(unix);
        missing
    }

    /// Whether Scryfall said, less than a week before `unix`, that it has no image at `path`.
    pub(crate) fn contains(&self, path: &str, unix: u64) -> bool {
        self.paths
            .get(path)
            .is_some_and(|&at| unix < at.saturating_add(MISSING_FOR))
    }

    /// Remembers that Scryfall has no image at `path`, in memory and on disk.
    pub(crate) fn remember(&mut self, path: &str, unix: u64) {
        self.forget_expired(unix);
        self.paths.insert(path.to_owned(), unix);
        if let Err(e) = write_atomically(&self.file, self.to_json().as_bytes()) {
            eprintln!("vellum_art: could not write {}: {e}", self.file.display());
        }
    }

    fn forget_expired(&mut self, unix: u64) {
        self.paths
            .retain(|_, &mut at| unix < at.saturating_add(MISSING_FOR));
    }

    fn to_json(&self) -> String {
        let mut entries: Vec<_> = self.paths.iter().collect();
        entries.sort();
        let body: Vec<String> = entries
            .into_iter()
            .map(|(path, at)| format!("\n  \"{path}\": {at}"))
            .collect();
        format!("{{{}\n}}\n", body.join(","))
    }
}

/// The entries of the file's text, or `None` when it is not an object of image paths to
/// whole numbers. Image paths need no escapes (`Image::parse` admits only lowercase hex
/// digits, letters of a few words, `-`, `_`, `.` and `/`), so neither key nor value does.
fn parse(text: &str) -> Option<HashMap<String, u64>> {
    let inner = text.trim().strip_prefix('{')?.strip_suffix('}')?.trim();
    let mut paths = HashMap::new();
    if inner.is_empty() {
        return Some(paths);
    }
    for entry in inner.split(',') {
        let (key, value) = entry.split_once(':')?;
        let key = key.trim().strip_prefix('"')?.strip_suffix('"')?;
        Image::parse(key)?;
        paths.insert(key.to_owned(), value.trim().parse().ok()?);
    }
    Some(paths)
}
