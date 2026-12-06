//! Detects Cargo target directories whose workspace has path dependencies outside its own root.
//!
//! Cargo hashes workspace members by their path relative to the workspace root, so their compiled
//! units keep the same metadata hash across worktrees. Path dependencies outside the workspace
//! root cannot be made relative to it, so Cargo hashes their full filesystem path instead. Every
//! such dependency and every workspace crate that depends on it gets a different metadata hash in
//! each worktree.
//!
//! Cloning such a target directory into a fresh tree still saves compiling registry crates, whose
//! paths live under `CARGO_HOME`. Overwriting a tree that already holds its own build of that
//! workspace destroys its path-hashed units, forces a cold rebuild of every affected crate, and
//! leaves the donor's unusable artifacts behind to bloat the tree toward its disk ceiling.
//!
//! A target directory belongs to the workspace whose root manifest is the nearest one above it
//! that has a `[workspace]` table. That root can be above the directory's parent, when the
//! directory holding the target directory has a Cargo configuration (`build.target-dir` and
//! `resolver.lockfile-path`) but no manifest of its own.

use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use ignite_core::traits::Result;
use ignite_git::{changed, refs, tracked};

/// Returns the subset of `dirs` (Cargo target directories relative to `tree_root`) whose Cargo
/// workspace declares at least one path dependency outside its own workspace root.
pub(super) fn protected_dirs(tree_root: &Path, dirs: &[String]) -> Vec<String> {
    dirs.iter()
        .filter(|dir| has_external_path_deps(tree_root, dir))
        .cloned()
        .collect()
}

/// The repo-relative directory prefixes of the workspaces owning `dirs` (Cargo target
/// directories relative to `tree_root`), or `None` when any of those workspaces has its root at
/// the repository root (so every tracked file belongs to it).
pub(super) fn workspace_prefixes(tree_root: &Path, dirs: &[String]) -> Option<Vec<String>> {
    let mut prefixes = Vec::with_capacity(dirs.len());
    for dir in dirs {
        prefixes.push(workspace_prefix(tree_root, dir)?);
    }
    Some(prefixes)
}

/// The modification time each file git lists in the tree at `to` gets: that of the file at the
/// same path in `from` when their content is the same, and the present time when it is not or
/// may not be (the paths that differ between the two trees' commits, or that either tree has
/// uncommitted). When `prefixes` is `Some`, only files under one of those workspace prefixes are
/// included, leaving other workspaces' modification times untouched.
pub(super) fn file_times(
    from: &Path,
    to: &Path,
    prefixes: Option<&[String]>,
) -> Result<Vec<(String, SystemTime, SystemTime)>> {
    let mut differing: HashSet<String> =
        changed::between(to, &refs::head(from)?, &refs::head(to)?)?
            .into_iter()
            .collect();
    differing.extend(changed::uncommitted(from)?);
    differing.extend(changed::uncommitted(to)?);
    let now = SystemTime::now();
    let mut times = Vec::new();
    for file in tracked::files(to)? {
        if let Some(prefixes) = prefixes
            && !prefixes.iter().any(|prefix| file.starts_with(prefix))
        {
            continue;
        }
        let read = match fs::symlink_metadata(to.join(&file)) {
            Ok(meta) if meta.is_file() => meta.modified()?,
            _ => continue,
        };
        let time = if differing.contains(&file) {
            now
        } else {
            match fs::symlink_metadata(from.join(&file)) {
                Ok(meta) if meta.is_file() => meta.modified()?,
                _ => now,
            }
        };
        times.push((file, time, read));
    }
    Ok(times)
}

/// The repo-relative directory prefix of the workspace owning `target_dir` (for example `"lib/"`
/// for `"lib/target"`), or `None` when that workspace's root is the repository root.
fn workspace_prefix(tree_root: &Path, target_dir: &str) -> Option<String> {
    let (root, _) = owning_workspace(tree_root, target_dir)?;
    let text = root
        .strip_prefix(tree_root)
        .ok()?
        .to_string_lossy()
        .replace('\\', "/");
    if text.is_empty() {
        None
    } else {
        Some(format!("{text}/"))
    }
}

/// The root directory and root manifest text of the Cargo workspace that owns `target_dir`
/// under `tree_root`: the nearest manifest with a `[workspace]` table in the target directory's
/// parent or above it, up to `tree_root`. When none has one, the nearest manifest is a package
/// that is its own workspace.
fn owning_workspace(tree_root: &Path, target_dir: &str) -> Option<(PathBuf, String)> {
    let target = tree_root.join(target_dir);
    let mut nearest = None;
    let mut dir = target.parent();
    while let Some(current) = dir {
        if let Ok(text) = fs::read_to_string(current.join("Cargo.toml")) {
            if declares_workspace(&text) {
                return Some((current.to_path_buf(), text));
            }
            nearest.get_or_insert((current.to_path_buf(), text));
        }
        if current == tree_root {
            break;
        }
        dir = current.parent();
    }
    nearest
}

/// Whether `manifest_text` has a `[workspace]` table.
fn declares_workspace(manifest_text: &str) -> bool {
    manifest_text
        .lines()
        .any(|raw| strip_comment(raw).trim() == "[workspace]")
}

/// Whether `target_dir` under `tree_root` belongs to a Cargo workspace that declares a path
/// dependency outside the workspace root.
pub(super) fn has_external_path_deps(tree_root: &Path, target_dir: &str) -> bool {
    let Some((ws_root, root_text)) = owning_workspace(tree_root, target_dir) else {
        return false;
    };
    let ws_root = ws_root.as_path();
    if manifest_escapes_workspace(&root_text, Path::new("")) {
        return true;
    }
    for member in workspace_members(ws_root, &root_text) {
        let manifest = ws_root.join(&member).join("Cargo.toml");
        if let Ok(text) = fs::read_to_string(&manifest)
            && manifest_escapes_workspace(&text, &member)
        {
            return true;
        }
    }
    false
}

/// Whether `manifest_text` (located at `rel_dir` inside its workspace root) declares any
/// dependency or patch `path = "..."` that resolves outside the workspace root.
fn manifest_escapes_workspace(manifest_text: &str, rel_dir: &Path) -> bool {
    let mut in_deps = false;
    for raw in manifest_text.lines() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[')
            && !rest.starts_with('[')
            && let Some(section) = rest.strip_suffix(']')
        {
            let section = section.trim();
            in_deps = is_dep_or_patch_section(section);
            continue;
        }
        if !in_deps {
            continue;
        }
        if let Some(dep_path) = quoted_after(line, "path")
            && escapes_root(rel_dir, dep_path)
        {
            return true;
        }
    }
    false
}

fn is_dep_or_patch_section(section: &str) -> bool {
    section == "dependencies"
        || section == "dev-dependencies"
        || section == "build-dependencies"
        || section.ends_with(".dependencies")
        || section.ends_with(".dev-dependencies")
        || section.ends_with(".build-dependencies")
        || section.contains(".dependencies.")
        || section.contains(".dev-dependencies.")
        || section.contains(".build-dependencies.")
        || section.starts_with("dependencies.")
        || section.starts_with("dev-dependencies.")
        || section.starts_with("build-dependencies.")
        || section.starts_with("patch.")
}

/// Returns `true` when resolving `dep_path` from `rel_dir` climbs above the workspace root.
fn escapes_root(rel_dir: &Path, dep_path: &str) -> bool {
    let dep = Path::new(dep_path);
    if dep.is_absolute() {
        return true;
    }
    let mut depth: isize = 0;
    for component in rel_dir.components().chain(dep.components()) {
        match component {
            Component::Normal(_) => depth += 1,
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    return true;
                }
            }
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) => return true,
        }
    }
    false
}

/// Workspace member directories relative to `ws_root`, from `[workspace] members = [...]`.
fn workspace_members(ws_root: &Path, root_text: &str) -> Vec<PathBuf> {
    let mut in_workspace = false;
    let mut in_members = false;
    let mut patterns = Vec::new();
    for raw in root_text.lines() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[')
            && !rest.starts_with('[')
            && let Some(section) = rest.strip_suffix(']')
        {
            in_workspace = section.trim() == "workspace";
            in_members = false;
            continue;
        }
        if !in_workspace {
            continue;
        }
        let scan = if in_members {
            line
        } else if let Some(after) = value_after(line, "members") {
            let Some(rest) = after.strip_prefix('[') else {
                continue;
            };
            in_members = true;
            rest
        } else {
            continue;
        };
        let (chunk, ended) = match scan.split_once(']') {
            Some((before, _)) => (before, true),
            None => (scan, false),
        };
        for item in quoted_strings(chunk) {
            patterns.push(item.to_owned());
        }
        if ended {
            in_members = false;
        }
    }
    let mut dirs = Vec::new();
    for pattern in patterns {
        expand_member(ws_root, &pattern, &mut dirs);
    }
    dirs
}

fn expand_member(ws_root: &Path, pattern: &str, out: &mut Vec<PathBuf>) {
    if let Some(prefix) = pattern.strip_suffix("/*") {
        let parent = ws_root.join(prefix);
        let Ok(entries) = fs::read_dir(&parent) else {
            return;
        };
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                let rel = Path::new(prefix).join(entry.file_name());
                out.push(rel);
            }
        }
    } else if !pattern.contains('*') {
        out.push(PathBuf::from(pattern));
    }
}

fn strip_comment(line: &str) -> &str {
    let mut in_quotes = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_quotes => escaped = true,
            '"' => in_quotes = !in_quotes,
            '#' if !in_quotes => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn value_after<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(key)?;
    if rest
        .chars()
        .next()
        .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-')
    {
        return None;
    }
    Some(rest.trim_start().strip_prefix('=')?.trim_start())
}

fn quoted_after<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let mut rest = line;
    while let Some(at) = rest.find(key) {
        let before = rest[..at].chars().next_back();
        let after = rest[at + key.len()..].trim_start();
        rest = &rest[at + key.len()..];
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-') {
            continue;
        }
        if let Some(value) = after.strip_prefix('=') {
            let value = value.trim_start().strip_prefix('"')?;
            return value.find('"').map(|end| &value[..end]);
        }
    }
    None
}

fn quoted_strings(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('"') {
        rest = &rest[start + 1..];
        let Some(end) = rest.find('"') else {
            break;
        };
        found.push(&rest[..end]);
        rest = &rest[end + 1..];
    }
    found
}
