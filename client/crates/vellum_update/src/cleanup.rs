//! Deleting versions and stored files that nothing needs.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::confined;
use crate::current::Current;
use crate::paths::{Layout, is_name};

/// What [`cleanup`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cleanup {
    /// The version folders and stored files it deleted.
    pub deleted: Vec<PathBuf>,
    /// The ones it could not delete, with the error. On Windows a loaded library cannot be
    /// deleted; the caller journals these and the next cleanup tries again.
    pub failed: Vec<(PathBuf, String)>,
}

/// Deletes every version folder other than `current`'s `current`, `previous`, `pending` and
/// the accepted version, which may be ready and waiting for a swap, and
/// every stored file that no kept version lists. `listed` gives the SHA-256 hashes of the stored
/// files a kept version lists, read from its manifest; when it returns `None` for one, every
/// stored file is kept. Nothing is deleted that is in or under one of `loaded`, the paths this
/// process has loaded, and nothing at all is deleted when `current` is `None`, since then no
/// one knows which versions are wanted. Downloads in `staging/` are left alone.
pub fn cleanup(
    layout: &Layout,
    current: Option<&Current>,
    loaded: &[PathBuf],
    listed: impl Fn(&str) -> Option<Vec<String>>,
) -> Cleanup {
    let mut done = Cleanup::default();
    let Some(current) = current else {
        return done;
    };
    let kept: Vec<&str> = [
        Some(current.current.as_str()),
        current.previous.as_deref(),
        current.pending.as_deref(),
        current
            .accepted
            .as_ref()
            .map(|accepted| accepted.sha.as_str()),
    ]
    .into_iter()
    .flatten()
    .filter(|sha| is_name(sha))
    .collect();
    let loaded: Vec<PathBuf> = loaded.iter().map(|path| canonical(path)).collect();
    let is_loaded = |path: &Path| {
        let path = canonical(path);
        loaded
            .iter()
            .any(|used| used.starts_with(&path) || path.starts_with(used))
    };

    match layout.read_dir_confined(Path::new("versions")) {
        Ok(version_entries) => {
            for (name, path) in version_entries {
                if kept.contains(&name.as_str()) {
                    continue;
                }
                let meta = match fs::symlink_metadata(&path) {
                    Ok(meta) => meta,
                    Err(error) => {
                        done.record(path, Err(error));
                        continue;
                    }
                };
                if confined::is_link_or_reparse(&meta) {
                    done.record(path.clone(), Err(confined::link_error(&path)));
                    continue;
                }
                if is_loaded(&path) {
                    continue;
                }
                let rel = Path::new("versions").join(&name);
                let result = if meta.file_type().is_dir() {
                    layout.remove_dir_all_confined(&rel)
                } else {
                    layout.remove_file_confined(&rel)
                };
                done.record(path, result);
            }
        }
        Err(error) => done.record(layout.versions(), Err(error)),
    }

    let mut needed = HashSet::new();
    for sha in &kept {
        match listed(sha) {
            Some(hashes) => needed.extend(hashes),
            None => return done,
        }
    }
    match layout.read_dir_confined(Path::new("store")) {
        Ok(store_entries) => {
            for (name, path) in store_entries {
                if needed.contains(&name) {
                    continue;
                }
                let meta = match fs::symlink_metadata(&path) {
                    Ok(meta) => meta,
                    Err(error) => {
                        done.record(path, Err(error));
                        continue;
                    }
                };
                if confined::is_link_or_reparse(&meta) {
                    done.record(path.clone(), Err(confined::link_error(&path)));
                    continue;
                }
                if is_loaded(&path) {
                    continue;
                }
                let result = layout.remove_file_confined(&Path::new("store").join(&name));
                done.record(path, result);
            }
        }
        Err(error) => done.record(layout.store(), Err(error)),
    }
    done
}

impl Cleanup {
    fn record(&mut self, path: PathBuf, result: std::io::Result<()>) {
        match result {
            Ok(()) => self.deleted.push(path),
            Err(error) => self.failed.push((path, error.to_string())),
        }
    }
}

/// The entries of `dir` by name, sorted; none when it cannot be read.
#[cfg(test)]
fn entries(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries: Vec<_> = read
        .flatten()
        .map(|entry| {
            (
                entry.file_name().to_string_lossy().into_owned(),
                entry.path(),
            )
        })
        .collect();
    entries.sort();
    entries
}

/// `path` with links and `..` resolved where it exists, so that a loaded path given through a
/// link still matches; otherwise `path` itself.
fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_owned())
}

#[cfg(test)]
mod tests {
    use serde_json::Map;

    use super::*;
    use crate::current::FORMAT;

    fn current() -> Current {
        Current {
            format: FORMAT,
            current: "cur".into(),
            previous: Some("prev".into()),
            pending: Some("pend".into()),
            bad: vec!["old1".into()],
            serial: 41,
            channel: "public".into(),
            accepted: None,
            extra: Map::new(),
        }
    }

    /// An update folder with versions `cur`, `prev`, `pend`, `old1` and `old2`, each listing the
    /// stored file of the same name, and one stored file `stray` that no version lists.
    fn folder() -> (tempfile::TempDir, Layout) {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path());
        fs::create_dir_all(layout.store()).unwrap();
        for sha in ["cur", "prev", "pend", "old1", "old2"] {
            fs::create_dir_all(layout.version(sha)).unwrap();
            fs::write(layout.manifest(sha), "{}").unwrap();
            fs::write(layout.version(sha).join("libvellum"), sha).unwrap();
            fs::write(layout.stored(sha), sha).unwrap();
        }
        fs::write(layout.stored("stray"), "").unwrap();
        fs::create_dir_all(layout.staging()).unwrap();
        fs::write(layout.partial("next"), "").unwrap();
        (dir, layout)
    }

    fn names(dir: &Path) -> Vec<String> {
        entries(dir).into_iter().map(|(name, _)| name).collect()
    }

    /// The `listed` of a folder from [`folder`]; it returns an `Option` because `listed` does.
    #[allow(clippy::unnecessary_wraps)]
    fn same_name(sha: &str) -> Option<Vec<String>> {
        Some(vec![sha.to_owned()])
    }

    #[test]
    fn keeps_current_previous_and_pending_and_what_they_list() {
        let (_dir, layout) = folder();
        let done = cleanup(&layout, Some(&current()), &[], same_name);
        assert!(done.failed.is_empty(), "{done:?}");
        assert_eq!(names(&layout.versions()), ["cur", "pend", "prev"]);
        assert_eq!(names(&layout.store()), ["cur", "pend", "prev"]);
        assert_eq!(names(&layout.staging()), ["next.part"]);
        assert_eq!(
            done.deleted.len(),
            5,
            "old1, old2 and their stored files, and stray"
        );
    }

    #[test]
    fn keeps_the_accepted_version_waiting_for_a_swap() {
        let (_dir, layout) = folder();
        let mut current = current();
        current.accepted = Some(crate::current::Accepted {
            serial: 42,
            sha: "old2".into(),
            manifest: String::new(),
        });
        let done = cleanup(&layout, Some(&current), &[], same_name);
        assert!(done.failed.is_empty(), "{done:?}");
        assert_eq!(names(&layout.versions()), ["cur", "old2", "pend", "prev"]);
        assert_eq!(names(&layout.store()), ["cur", "old2", "pend", "prev"]);
    }

    #[test]
    fn skips_a_loaded_path() {
        let (_dir, layout) = folder();
        let loaded = [
            layout.version("old2").join("libvellum"),
            layout.stored("stray"),
        ];
        cleanup(&layout, Some(&current()), &loaded, same_name);
        assert_eq!(names(&layout.versions()), ["cur", "old2", "pend", "prev"]);
        assert_eq!(names(&layout.store()), ["cur", "pend", "prev", "stray"]);
    }

    #[test]
    fn keeps_the_store_when_a_kept_manifest_is_unreadable() {
        let (_dir, layout) = folder();
        let listed = |sha: &str| (sha != "prev").then(|| vec![sha.to_owned()]);
        cleanup(&layout, Some(&current()), &[], listed);
        assert_eq!(names(&layout.versions()), ["cur", "pend", "prev"]);
        assert_eq!(names(&layout.store()).len(), 6);
    }

    #[test]
    fn deletes_nothing_without_current_json() {
        let (_dir, layout) = folder();
        let done = cleanup(&layout, None, &[], same_name);
        assert_eq!(done, Cleanup::default());
        assert_eq!(names(&layout.versions()).len(), 5);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlink_traversal_and_leaves_outside_sentinel_untouched() {
        use std::os::unix::fs::symlink;

        let outside = tempfile::tempdir().unwrap();
        let outside_dir = outside.path().join("target");
        fs::create_dir_all(&outside_dir).unwrap();
        let sentinel = outside_dir.join("sentinel.txt");
        fs::write(&sentinel, "untouched").unwrap();

        let (_dir, layout) = folder();
        fs::remove_dir_all(layout.version("old1")).unwrap();
        symlink(&outside_dir, layout.version("old1")).unwrap();
        symlink(&outside_dir, layout.version("old2").join("escape")).unwrap();
        fs::remove_file(layout.stored("stray")).unwrap();
        symlink(&sentinel, layout.stored("stray")).unwrap();

        let done = cleanup(&layout, Some(&current()), &[], same_name);
        assert_eq!(fs::read_to_string(&sentinel).unwrap(), "untouched");
        assert!(
            done.failed
                .iter()
                .any(|(path, _)| *path == layout.version("old1"))
        );
        assert!(
            done.failed
                .iter()
                .any(|(path, _)| *path == layout.version("old2"))
        );
        assert!(
            done.failed
                .iter()
                .any(|(path, _)| *path == layout.stored("stray"))
        );
    }
}
