//! Input resolution: from a family's `inputs` patterns to the concrete paths a check reads, and
//! from those paths to the git object IDs that its input hash covers.
//!
//! An `inputs` entry is one of four things (see [`InputPattern`]):
//!
//! - A path pattern, relative to the checkout's root. A literal path names a tracked file or a
//!   directory that holds tracked files. A pattern ending in `/**` names that directory, so its
//!   one tree ID covers every file below it, files added later included. Any other pattern is a
//!   glob over the tracked files, where `*` and `?` match within one path segment and `**`
//!   matches any number of segments.
//! - `crate:<package>`: the directory of that workspace package and of every workspace package
//!   it depends on, transitively, development and build dependencies included.
//! - `crate-lib:<package>`: the same without development dependencies, and excluding each
//!   package's `tests/`, `benches/` and `examples/` directories.
//! - `crate-closure`: the same as `crate:<package>`, starting from the package that holds the
//!   check.
//!
//! A family that reads a Cargo package also reads its workspace's manifest (which holds the
//! shared dependency versions, lints and profiles), its lock file and the nearest toolchain
//! file, so all three are added whenever a crate pattern is resolved. A workspace's lock file
//! need not sit beside its root manifest: Cargo's `resolver.lockfile-path` setting can keep it in
//! a directory below the root, which [`Package::workspace`] then names and [`Package::root`]
//! does not. A family that reads
//! only paths has no use for a Cargo lock file, so none is added for it.
//!
//! The crate graph comes from `cargo metadata --format-version 1 --no-deps`, passed in as text,
//! and the tracked files from the caller: this module does no I/O.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use serde::Deserialize;

use crate::ids::Oid;
use crate::manifest::{InputPattern, Manifest};
use crate::traits::{Git, Result as GitResult};

#[path = "inputs_changed.rs"]
mod changed;
pub use changed::ChangedPaths;

/// The lock file name Cargo writes at a workspace's root.
const LOCK_FILE: &str = "Cargo.lock";

/// The manifest at a workspace's root.
const WORKSPACE_MANIFEST: &str = "Cargo.toml";

/// The toolchain file names rustup looks for, in the order it prefers them.
const TOOLCHAIN_FILES: &[&str] = &["rust-toolchain.toml", "rust-toolchain"];

/// Package subdirectories that hold only test, benchmark or example targets and are excluded
/// by `crate-lib:<package>`.
const NON_LIB_DIRS: &[&str] = &["tests", "benches", "examples"];

/// One workspace package, as `cargo metadata` reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    /// The package's directory, relative to the checkout's root.
    pub dir: String,
    /// Path dependency directories relative to the checkout, including development dependencies.
    pub dep_dirs: Vec<String>,
    /// Path dependency directories relative to the checkout, excluding development dependencies.
    pub runtime_dep_dirs: Vec<String>,
    /// The directory that identifies the package's workspace, relative to the checkout's root:
    /// the directory of the workspace's lock file, where its Cargo configuration and target
    /// directory are and where its builds run. It is the same as `root` unless the lock file is
    /// kept below the root manifest.
    pub workspace: String,
    /// The directory of the workspace's root manifest, relative to the checkout's root: Cargo's
    /// `workspace_root`, which the compiler's relative paths start from.
    pub root: String,
}

/// The workspace packages of every Cargo workspace a family reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CrateGraph {
    pub packages: Vec<Package>,
}

/// A pattern that names nothing that exists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputError {
    pub pattern: String,
    pub message: String,
}

impl fmt::Display for InputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.pattern, self.message)
    }
}

impl std::error::Error for InputError {}

fn input_error(pattern: impl Into<String>, message: impl Into<String>) -> InputError {
    InputError {
        pattern: pattern.into(),
        message: message.into(),
    }
}

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<MetadataPackage>,
    workspace_root: String,
}

#[derive(Deserialize)]
struct MetadataPackage {
    name: String,
    manifest_path: String,
    dependencies: Vec<MetadataDependency>,
}

#[derive(Deserialize)]
struct MetadataDependency {
    /// Set only for a path dependency, which is how a workspace package depends on another.
    path: Option<String>,
    /// `None` for normal dependencies, `"build"` for build-dependencies, `"dev"` for
    /// dev-dependencies.
    #[serde(default)]
    kind: Option<String>,
}

impl CrateGraph {
    /// Adds the packages of one workspace from the JSON of
    /// `cargo metadata --format-version 1 --no-deps`. `checkout` is the checkout's absolute
    /// root, which the paths in the JSON are made relative to.
    pub fn add_workspace(&mut self, metadata: &str, checkout: &str) -> Result<(), InputError> {
        self.add_workspace_at(metadata, checkout, None)
    }

    /// [`CrateGraph::add_workspace`] for a workspace whose lock file is in `home`, a directory
    /// relative to the checkout's root, which becomes each package's [`Package::workspace`].
    /// With `None`, the workspace's root manifest's directory is used.
    pub fn add_workspace_at(
        &mut self,
        metadata: &str,
        checkout: &str,
        home: Option<&str>,
    ) -> Result<(), InputError> {
        let parsed: Metadata = serde_json::from_str(metadata)
            .map_err(|e| input_error("cargo metadata", e.to_string()))?;
        let root = relative(&parsed.workspace_root, checkout)?;
        let workspace = home.map_or_else(|| root.clone(), |home| home.replace('\\', "/"));
        for package in &parsed.packages {
            let manifest = relative(&package.manifest_path, checkout)?;
            let dir = manifest
                .rsplit_once('/')
                .map_or(String::new(), |(dir, _)| dir.to_owned());
            let mut dep_dirs: Vec<String> = package
                .dependencies
                .iter()
                .filter_map(|d| relative(d.path.as_deref()?, checkout).ok())
                .collect();
            dep_dirs.sort();
            dep_dirs.dedup();
            let mut runtime_dep_dirs: Vec<String> = package
                .dependencies
                .iter()
                .filter(|d| d.kind.as_deref() != Some("dev"))
                .filter_map(|d| relative(d.path.as_deref()?, checkout).ok())
                .collect();
            runtime_dep_dirs.sort();
            runtime_dep_dirs.dedup();
            self.packages.push(Package {
                name: package.name.clone(),
                dir,
                dep_dirs,
                runtime_dep_dirs,
                workspace: workspace.clone(),
                root: root.clone(),
            });
        }
        Ok(())
    }

    fn package(&self, name: &str) -> Option<&Package> {
        self.packages.iter().find(|p| p.name == name)
    }
}

/// `path` relative to `root`, with `/` between its parts.
///
/// On Windows `cargo metadata` separates with backslashes (`D:\repo\.worktrees\landing-1`)
/// while the checkout's path from git uses `/` (`D:/repo`), so on cygnus every workspace was
/// "not inside" its tree and tip verification failed. Both are compared with `/`.
fn relative(path: &str, root: &str) -> Result<String, InputError> {
    let (path, root) = (path.replace('\\', "/"), root.replace('\\', "/"));
    let root = root.trim_end_matches('/');
    let rest = path
        .strip_prefix(root)
        .filter(|rest| rest.is_empty() || rest.starts_with('/'))
        .ok_or_else(|| input_error(&path, format!("is not inside {root}")))?;
    Ok(rest.trim_start_matches('/').to_owned())
}

/// The sorted, deduplicated paths (files and directories) that `patterns` name. `test_package`
/// is the package holding the check, which `crate-closure` starts from; `tracked` lists every
/// file git tracks in the checkout. A path inside a directory that is also named is dropped,
/// because the directory's tree ID covers it.
pub fn resolve(
    patterns: &[InputPattern],
    test_package: Option<&str>,
    graph: &CrateGraph,
    tracked: &[String],
) -> Result<Vec<String>, InputError> {
    let mut paths = BTreeSet::new();
    let mut crates = BTreeSet::new();
    let mut lib_crates = BTreeSet::new();
    for pattern in patterns {
        match pattern {
            InputPattern::Path(text) => paths.extend(match_path(text, tracked)?),
            InputPattern::Crate(package) => crates.extend(closure(package, graph)?),
            InputPattern::CrateLib(package) => lib_crates.extend(closure_lib(package, graph)?),
            InputPattern::CrateClosure => {
                let package = test_package.ok_or_else(|| {
                    input_error("crate-closure", "the check belongs to no package")
                })?;
                crates.extend(closure(package, graph)?);
            }
        }
    }
    let mut workspaces = BTreeSet::new();
    let mut roots = BTreeSet::new();
    for name in &crates {
        let package = graph
            .package(name)
            .ok_or_else(|| input_error(name.clone(), "is not a workspace package"))?;
        paths.insert(package.dir.clone());
        workspaces.insert(package.workspace.as_str());
        roots.insert(package.root.as_str());
    }
    for name in &lib_crates {
        let package = graph
            .package(name)
            .ok_or_else(|| input_error(name.clone(), "is not a workspace package"))?;
        workspaces.insert(package.workspace.as_str());
        roots.insert(package.root.as_str());
        if crates.contains(name) {
            continue;
        }
        let excluded: Vec<InputPattern> = NON_LIB_DIRS
            .iter()
            .map(|dir| InputPattern::Path(format!("{}/**", join(&package.dir, dir))))
            .collect();
        paths.extend(uncovered(
            std::slice::from_ref(&package.dir),
            &excluded,
            tracked,
        ));
    }
    for workspace in workspaces {
        for name in [LOCK_FILE, WORKSPACE_MANIFEST] {
            let file = join(workspace, name);
            if tracked.contains(&file) {
                paths.insert(file);
            }
        }
        if let Some(toolchain) = toolchain_file(workspace, tracked) {
            paths.insert(toolchain);
        }
    }
    for root in roots {
        let manifest = join(root, WORKSPACE_MANIFEST);
        if tracked.contains(&manifest) {
            paths.insert(manifest);
        }
    }
    Ok(outermost(paths))
}

/// The package and its transitive dependencies in the configured workspaces, sorted.
pub fn closure(package: &str, graph: &CrateGraph) -> Result<Vec<String>, InputError> {
    walk_closure(package, graph, "crate", |p| &p.dep_dirs)
}

/// The package and its transitive non-dev (normal and build) dependencies in the configured
/// workspaces, sorted.
pub fn closure_lib(package: &str, graph: &CrateGraph) -> Result<Vec<String>, InputError> {
    walk_closure(package, graph, "crate-lib", |p| &p.runtime_dep_dirs)
}

fn walk_closure(
    package: &str,
    graph: &CrateGraph,
    prefix: &str,
    deps: impl Fn(&Package) -> &[String],
) -> Result<Vec<String>, InputError> {
    let mut seen = BTreeSet::new();
    let start = graph
        .package(package)
        .ok_or_else(|| input_error(format!("{prefix}:{package}"), "names no workspace package"))?;
    let mut stack = vec![start];
    while let Some(found) = stack.pop() {
        if !seen.insert(found.name.clone()) {
            continue;
        }
        stack.extend(
            deps(found)
                .iter()
                .filter_map(|dir| graph.packages.iter().find(|p| &p.dir == dir)),
        );
    }
    Ok(seen.into_iter().collect())
}

/// Whether `path` lies inside one of `pkg_dir`'s non-library subdirectories (`tests/`,
/// `benches/`, `examples/`).
fn is_non_lib_path(path: &str, pkg_dir: &str) -> bool {
    NON_LIB_DIRS
        .iter()
        .any(|excluded| is_within(path, &join(pkg_dir, excluded)))
}

/// The paths of `changed` that `patterns` can read, in order. Unlike [`resolve`], this matches
/// the patterns against the changed paths themselves, so a deleted file still counts. A crate
/// pattern reads its packages' directories and their workspace's manifest, lock file and any
/// toolchain file above it; `crate-lib:` excludes `tests/`, `benches/`, `examples/` and
/// dev-dependencies; `crate-closure` stands for every package, since the checks it belongs to
/// are not known here. A `crate:` or `crate-lib:` pattern that names no package is an error.
pub fn touched(
    patterns: &[InputPattern],
    graph: &CrateGraph,
    changed: &[String],
) -> Result<Vec<String>, InputError> {
    let mut globs: Vec<&str> = Vec::new();
    let mut crates = BTreeSet::new();
    let mut lib_crates = BTreeSet::new();
    for pattern in patterns {
        match pattern {
            InputPattern::Path(text) => globs.push(text),
            InputPattern::Crate(package) => crates.extend(closure(package, graph)?),
            InputPattern::CrateLib(package) => lib_crates.extend(closure_lib(package, graph)?),
            InputPattern::CrateClosure => {
                crates.extend(graph.packages.iter().map(|p| p.name.clone()));
            }
        }
    }
    let mut dirs = Vec::new();
    let mut lib_dirs = Vec::new();
    let mut workspaces = BTreeSet::new();
    let mut roots = BTreeSet::new();
    for name in &crates {
        let package = graph
            .package(name)
            .ok_or_else(|| input_error(name.clone(), "is not a workspace package"))?;
        dirs.push(package.dir.as_str());
        workspaces.insert(package.workspace.as_str());
        roots.insert(package.root.as_str());
    }
    for name in &lib_crates {
        let package = graph
            .package(name)
            .ok_or_else(|| input_error(name.clone(), "is not a workspace package"))?;
        if !crates.contains(name) {
            lib_dirs.push(package.dir.as_str());
        }
        workspaces.insert(package.workspace.as_str());
        roots.insert(package.root.as_str());
    }
    let reads = |path: &str| {
        globs.iter().any(|pattern| path_matches(pattern, path))
            || dirs.iter().any(|dir| is_within(path, dir))
            || lib_dirs
                .iter()
                .any(|dir| is_within(path, dir) && !is_non_lib_path(path, dir))
            || workspaces.iter().any(|workspace| {
                [LOCK_FILE, WORKSPACE_MANIFEST]
                    .iter()
                    .any(|name| path == join(workspace, name))
                    || is_toolchain_above(path, workspace)
            })
            || roots
                .iter()
                .any(|root| path == join(root, WORKSPACE_MANIFEST))
    };
    Ok(changed.iter().filter(|p| reads(p)).cloned().collect())
}

/// Whether `patterns` can read any of the `changed` paths: the same answer as
/// `!touched(patterns, graph, changed).is_empty()`, but found with lookups in the index instead
/// of by testing each changed path against each pattern. The scope of a landing that changed
/// thousands of files is decided with this.
pub fn touches(
    patterns: &[InputPattern],
    graph: &CrateGraph,
    changed: &ChangedPaths,
) -> Result<bool, InputError> {
    let mut crates = BTreeSet::new();
    let mut lib_crates = BTreeSet::new();
    let mut touched = false;
    for pattern in patterns {
        match pattern {
            InputPattern::Path(text) => touched = touched || changed.any_matches(text),
            InputPattern::Crate(package) => crates.extend(closure(package, graph)?),
            InputPattern::CrateLib(package) => lib_crates.extend(closure_lib(package, graph)?),
            InputPattern::CrateClosure => {
                crates.extend(graph.packages.iter().map(|p| p.name.clone()));
            }
        }
    }
    let mut workspaces = BTreeSet::new();
    let mut roots = BTreeSet::new();
    for name in &crates {
        let package = graph
            .package(name)
            .ok_or_else(|| input_error(name.clone(), "is not a workspace package"))?;
        touched = touched || changed.any_matches(&package.dir);
        workspaces.insert(package.workspace.as_str());
        roots.insert(package.root.as_str());
    }
    for name in &lib_crates {
        let package = graph
            .package(name)
            .ok_or_else(|| input_error(name.clone(), "is not a workspace package"))?;
        if !touched && !crates.contains(name) {
            touched = changed.contains(&package.dir)
                || changed
                    .below(&package.dir)
                    .iter()
                    .any(|path| !is_non_lib_path(path, &package.dir));
        }
        workspaces.insert(package.workspace.as_str());
        roots.insert(package.root.as_str());
    }
    if touched {
        return Ok(true);
    }
    let in_workspace = |workspace: &str| {
        [LOCK_FILE, WORKSPACE_MANIFEST]
            .iter()
            .any(|name| changed.contains(&join(workspace, name)))
            || toolchain_dirs(workspace).any(|dir| {
                TOOLCHAIN_FILES
                    .iter()
                    .any(|name| changed.contains(&join(dir, name)))
            })
    };
    Ok(workspaces.into_iter().any(in_workspace)
        || roots
            .into_iter()
            .any(|root| changed.contains(&join(root, WORKSPACE_MANIFEST))))
}

/// `workspace` and each directory above it, up to the checkout's root.
fn toolchain_dirs(workspace: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(workspace), |dir| {
        if dir.is_empty() {
            None
        } else {
            Some(dir.rsplit_once('/').map_or("", |(parent, _)| parent))
        }
    })
}

thread_local! {
    /// How many times this thread has tested a path pattern against one path: see
    /// [`matches_tried`].
    static MATCHES_TRIED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many times this thread has tested a path pattern against one path, with
/// [`path_matches`]. Tests compare it before and after planning a
/// large change, so that matching every changed path against every check's patterns, which
/// grows with both, fails a test rather than a landing.
pub fn matches_tried() -> u64 {
    MATCHES_TRIED.with(std::cell::Cell::get)
}

fn count_matches(n: usize) {
    MATCHES_TRIED.with(|tried| tried.set(tried.get() + n as u64));
}

/// Whether the path pattern `pattern` names `path` or a directory that holds it.
pub fn path_matches(pattern: &str, path: &str) -> bool {
    count_matches(1);
    if let Some(dir) = pattern.strip_suffix("/**")
        && !has_wildcard(dir)
    {
        return is_within(path, dir);
    }
    if !has_wildcard(pattern) {
        return is_within(path, pattern.trim_end_matches('/'));
    }
    let segments: Vec<&str> = pattern.split('/').collect();
    let parts: Vec<&str> = path.split('/').collect();
    // A glob that names a directory covers every file below it.
    (1..=parts.len()).any(|n| glob(&segments, &parts[..n]))
}

/// Whether `path` is a toolchain file in `workspace` or a directory above it.
fn is_toolchain_above(path: &str, workspace: &str) -> bool {
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    TOOLCHAIN_FILES.contains(&name) && is_within(workspace, dir)
}

/// Each of `paths` with its git object ID in the working tree `tree`, sorted by path.
pub fn object_ids(git: &dyn Git, tree: &Path, paths: &[String]) -> GitResult<Vec<(String, Oid)>> {
    let mut ids = git.object_ids(tree, paths)?;
    ids.sort();
    Ok(ids)
}

/// What scores and admission group changes by. The workspace package that holds a path, or
/// outside every package the path's second-level directory (or its first-level directory, or
/// the file itself, for a path that is not that deep).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Area {
    Package(String),
    Directory(String),
}

impl fmt::Display for Area {
    /// A package prints as its name and a directory with a trailing `/`, so the two never meet.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Area::Package(name) => f.write_str(name),
            Area::Directory(dir) => write!(f, "{dir}/"),
        }
    }
}

/// The area that holds `path`, relative to the checkout's root.
pub fn area(path: &str, graph: &CrateGraph) -> Area {
    let package = graph
        .packages
        .iter()
        .filter(|p| !p.dir.is_empty() && is_within(path, &p.dir))
        .max_by_key(|p| p.dir.len());
    if let Some(package) = package {
        return Area::Package(package.name.clone());
    }
    Area::Directory(directory_area(path))
}

/// The area name of a path outside every package: its first two directories, or its first
/// directory when it is directly inside one, or the file's own name when it is at the top.
/// Admission and scores both group by this, so they agree on every path.
pub fn directory_area(path: &str) -> String {
    let segments: Vec<&str> = path.split('/').collect();
    let depth = if segments.len() > 2 { 2 } else { 1 };
    segments[..depth].join("/")
}

/// One problem `lint` found: the manifest key and the pattern at fault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LintFinding {
    /// Such as `family.rust.inputs[1]`.
    pub key: String,
    pub error: InputError,
}

impl fmt::Display for LintFinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.key, self.error)
    }
}

/// Every pattern in `manifest` that matches no tracked file, every `crate:` that names no
/// workspace package, and every key of a family's `package_inputs` that names no workspace
/// package, in the order of the manifest's keys.
pub fn lint(manifest: &Manifest, graph: &CrateGraph, tracked: &[String]) -> Vec<LintFinding> {
    // Each list by its key, with the package a `package_inputs` list is for.
    let mut lists: BTreeMap<String, (Option<&str>, &[InputPattern])> = BTreeMap::new();
    for (name, declared) in &manifest.families {
        let family = &declared.family;
        lists.insert(format!("family.{name}.inputs"), (None, &family.inputs));
        for (package, patterns) in &family.package_inputs {
            let key = format!("family.{name}.package_inputs.{package}");
            lists.insert(key, (Some(package), patterns));
        }
    }
    for (name, product) in &manifest.products {
        lists.insert(format!("product.{name}.inputs"), (None, &product.inputs));
    }
    let mut findings = Vec::new();
    for (key, (package, patterns)) in lists {
        if let Some(package) = package
            && graph.package(package).is_none()
        {
            findings.push(LintFinding {
                key: key.clone(),
                error: input_error(package, "names no workspace package"),
            });
        }
        for (index, pattern) in patterns.iter().enumerate() {
            let checked = match pattern {
                InputPattern::Path(text) => match_path(text, tracked).map(drop),
                InputPattern::Crate(package) => closure(package, graph).map(drop),
                InputPattern::CrateLib(package) => closure_lib(package, graph).map(drop),
                InputPattern::CrateClosure => Ok(()),
            };
            if let Err(error) = checked {
                findings.push(LintFinding {
                    key: format!("{key}[{index}]"),
                    error,
                });
            }
        }
    }
    findings
}

/// The paths a path pattern names; an error if it names nothing tracked.
fn match_path(pattern: &str, tracked: &[String]) -> Result<Vec<String>, InputError> {
    let none = || input_error(pattern, "matches no tracked file");
    if let Some(dir) = pattern.strip_suffix("/**")
        && !has_wildcard(dir)
    {
        return if tracked.iter().any(|f| is_within(f, dir) && f != dir) {
            Ok(vec![dir.to_owned()])
        } else {
            Err(none())
        };
    }
    if !has_wildcard(pattern) {
        let path = pattern.trim_end_matches('/');
        return if tracked.iter().any(|f| is_within(f, path)) {
            Ok(vec![path.to_owned()])
        } else {
            Err(none())
        };
    }
    let segments: Vec<&str> = pattern.split('/').collect();
    let matched: Vec<String> = tracked
        .iter()
        .filter(|f| glob(&segments, &f.split('/').collect::<Vec<_>>()))
        .cloned()
        .collect();
    if matched.is_empty() {
        Err(none())
    } else {
        Ok(matched)
    }
}

fn has_wildcard(text: &str) -> bool {
    text.contains(['*', '?'])
}

/// Whether the path segments match the pattern segments, `**` standing for any number of them.
fn glob(pattern: &[&str], path: &[&str]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((&"**", rest)) => (0..=path.len()).any(|skip| glob(rest, &path[skip..])),
        Some((first, rest)) => path
            .split_first()
            .is_some_and(|(segment, tail)| segment_matches(first, segment) && glob(rest, tail)),
    }
}

/// Whether one segment matches a pattern of literal characters, `*` and `?`.
fn segment_matches(pattern: &str, segment: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let segment: Vec<char> = segment.chars().collect();
    let (mut p, mut s) = (0, 0);
    // Where the last `*` was, and the segment position it has consumed up to.
    let mut star: Option<(usize, usize)> = None;
    while s < segment.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == segment[s]) {
            p += 1;
            s += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, s));
            p += 1;
        } else if let Some((star_p, star_s)) = star {
            p = star_p + 1;
            s = star_s + 1;
            star = Some((star_p, star_s + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

/// Whether `path` is `dir` or lies below it.
pub fn is_within(path: &str, dir: &str) -> bool {
    dir.is_empty()
        || path == dir
        || path
            .strip_prefix(dir)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}

/// The toolchain file rustup would use for a workspace: the first one found in its directory
/// or the nearest directory above it.
fn toolchain_file(workspace: &str, tracked: &[String]) -> Option<String> {
    let mut dir = Some(workspace);
    while let Some(current) = dir {
        for name in TOOLCHAIN_FILES {
            let candidate = join(current, name);
            if tracked.contains(&candidate) {
                return Some(candidate);
            }
        }
        dir = match current.rsplit_once('/') {
            Some((parent, _)) => Some(parent),
            None if current.is_empty() => None,
            None => Some(""),
        };
    }
    None
}

/// `paths` without what the path patterns in `covered` name. A path that holds no covered file
/// is kept whole. A covered file is dropped. A directory that holds both covered and uncovered
/// files is replaced by the largest paths below it that hold no covered file, so that its other
/// files are still hashed by the tree IDs of their own directories. Crate patterns in `covered`
/// name nothing. `tracked` lists every file git tracks in the checkout.
///
/// A check whose `digest` is computed from a family's `digest_inputs` hashes the paths it
/// inherits from its products through this, since its digest already says what of those files
/// it depends on.
pub fn uncovered(paths: &[String], covered: &[InputPattern], tracked: &[String]) -> Vec<String> {
    let globs: Vec<&str> = covered
        .iter()
        .filter_map(|pattern| match pattern {
            InputPattern::Path(glob) => Some(glob.as_str()),
            InputPattern::Crate(_) | InputPattern::CrateLib(_) | InputPattern::CrateClosure => None,
        })
        .collect();
    let is_covered = |file: &str| globs.iter().any(|glob| path_matches(glob, file));
    // Every covered file and every directory above one: a path in this set cannot be hashed
    // whole.
    let mut mixed: BTreeSet<&str> = BTreeSet::new();
    for file in tracked.iter().filter(|f| is_covered(f)) {
        mixed.insert(file);
        let mut rest = file.as_str();
        while let Some((dir, _)) = rest.rsplit_once('/') {
            mixed.insert(dir);
            rest = dir;
        }
        // The checkout's root, which an empty path names.
        mixed.insert("");
    }
    if mixed.is_empty() {
        return paths.to_vec();
    }
    let mut kept = BTreeSet::new();
    for path in paths {
        if !mixed.contains(path.as_str()) {
            kept.insert(path.clone());
            continue;
        }
        // The highest path below `path`, on the way to each uncovered file, that holds no
        // covered file.
        for file in tracked
            .iter()
            .filter(|f| is_within(f, path) && !is_covered(f))
        {
            let mut start = if path.is_empty() { 0 } else { path.len() + 1 };
            let largest = loop {
                let end = file[start..].find('/').map_or(file.len(), |at| start + at);
                let prefix = &file[..end];
                if !mixed.contains(prefix) {
                    break prefix;
                }
                start = end + 1;
            };
            kept.insert(largest.to_owned());
        }
    }
    outermost(kept)
}

/// The paths with every path inside another of them removed.
pub fn outermost(paths: BTreeSet<String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    // Sorting puts `a` before `a/b`, but `a-b` sorts between them, so test against every kept
    // path rather than only the last.
    for path in paths {
        if !kept.iter().any(|dir| is_within(&path, dir)) {
            kept.push(path);
        }
    }
    kept
}

#[cfg(test)]
#[path = "inputs_tests.rs"]
mod tests;
