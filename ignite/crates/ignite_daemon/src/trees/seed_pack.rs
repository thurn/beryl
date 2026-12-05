//! Seeding a cloud session's checkout from a packed build that a fleet machine made of a green
//! commit and the hub copied to a public mirror (`[hub.mirror] url`).
//!
//! A container starts with no build of the commit it leases, and on 2026-12-01 a container's
//! first build of the engine's tests took 2,096 s on its 4 cores. A fleet machine on the same
//! operating system keeps a build of each green commit with the container's Cargo settings and
//! packs it as `cloud-target-<commit>.tar.zst`: a `zstd` tar of the repository's Cargo target
//! directories (without `incremental/`) and `cloud-pack.json`, which names the machine's
//! checkout (`root`), its `CARGO_HOME`, its `rustc -V`, and the modification time of every file
//! git lists and every directory of the checkout outside the target directories. The mirror
//! stores the pack in parts: `<name>.parts` lists each part's object name and size, one per
//! line, and is written after every part, so a missing index means the pack is not there.
//!
//! [`Trees::unpack_cloud_pack`] takes the pack of the leased commit or of its nearest
//! first-parent ancestor (at most [`ANCESTORS`] back), downloads its parts in parallel with
//! `curl`, and unpacks it beside the checkout. Then, as a seed from another tree does
//! (`seed.rs`), it makes the build look to Cargo as it looked on the machine that made it:
//!
//! - Each file whose content at the leased commit is its content at the pack's commit takes the
//!   recorded time. Every other file (changed between the two commits, uncommitted, or not in
//!   the pack's list) is touched now, so the units that read it are rebuilt.
//! - Each directory takes the recorded time unless an entry directly in it was added or deleted
//!   since (a rename is both), because several build scripts watch a directory.
//! - The machine's checkout in Cargo's dependency files and build scripts' output is rewritten to
//!   this checkout. For `CARGO_HOME`, Cargo hashes the absolute path of every registry crate's
//!   source into each unit's fingerprint JSON (`path`), which `rewrite_target` cannot rewrite; so
//!   unpacking instead points the pack's `CARGO_HOME` path as a symlink to this machine's
//!   `CARGO_HOME` and records it beside the checkout for builds and checks to pass as
//!   `CARGO_HOME`. When that symlink cannot be placed (for example on Windows or when the path is
//!   already a real directory), unpacking falls back to rewriting `CARGO_HOME` in dependency
//!   files and build script outputs.
//!
//! The manifest may also list folders that go outside the checkout (`outside`), each at a path
//! under the home directory: a build that a tool keeps there, such as one in a target directory
//! of its own. Each is rewritten the same way, plus the path it was built at to the path it goes
//! to, and each of its `stamps` (a file whose whole content names the checkout that built the
//! folder) is rewritten to name this checkout. Such a folder replaces what is at its path before
//! the checkout's own directories are swapped.
//!
//! Only then are the checkout's target directories swapped for the unpacked ones, by renames, so
//! a failure or a killed process before the swap leaves the checkout's own build as it was. A
//! pack built by another `rustc` is never swapped in, since Cargo would rebuild all of it.

use std::collections::HashSet;
use std::fs;
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ignite_core::ids::{Commit, TreeId};
use ignite_git::{changed, refs, tracked};
use serde::Deserialize;

use super::Trees;
use super::seed::{Seeding, path_pair, rewrite_target, set_modified};

/// How many first-parent ancestors of the leased commit are tried for a pack after the commit
/// itself: the fleet machine packs a green commit about every 10 minutes, so a pack this many
/// commits back still leaves little to build.
pub const ANCESTORS: usize = 30;

/// The file at the pack's root that describes it.
const MANIFEST: &str = "cloud-pack.json";

/// The pack format this code reads.
const VERSION: u32 = 1;

/// `cloud-pack.json`.
#[derive(Deserialize)]
struct Manifest {
    version: u32,
    commit: String,
    root: String,
    cargo_home: String,
    rustc: String,
    /// Each path relative to the root, with its modification time in nanoseconds since the
    /// epoch.
    times: Vec<(String, u64)>,
    /// The folders that go outside the checkout. A pack from before they existed has none.
    #[serde(default)]
    outside: Vec<Outside>,
}

/// A folder of the pack that goes under the home directory rather than into the checkout.
#[derive(Deserialize)]
struct Outside {
    /// The folder at the pack's root.
    dir: String,
    /// Where it goes, relative to the home directory.
    home: String,
    /// The absolute path it was built at, rewritten to where it goes.
    built_at: String,
    /// Files in it, relative to it, whose whole content is the checkout that built it.
    #[serde(default)]
    stamps: Vec<String>,
}

/// What a pack seed did.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The checkout's target directories were replaced by the pack of `commit`, `behind`
    /// first-parent commits before the leased one.
    Unpacked {
        commit: Commit,
        behind: usize,
        bytes: u64,
        /// The target directories replaced, relative to the checkout.
        dirs: Vec<String>,
        /// How many files git lists that were touched now rather than given the pack's time.
        touched: usize,
        /// The folders placed outside the checkout, as absolute paths.
        outside: Vec<PathBuf>,
    },
    /// Nothing was changed, for the reason given.
    Skipped(String),
}

/// One unpack, as [`unpack`] needs it.
pub struct Pack<'a> {
    /// The mirror's address, without a trailing `/`.
    pub url: &'a str,
    pub checkout: &'a Path,
    /// The directories of the checkout that may be Cargo target directories; those the pack
    /// holds are replaced.
    pub dirs: &'a [String],
    /// `rustc -V` here.
    pub rustc: &'a str,
    /// This machine's `CARGO_HOME`.
    pub cargo_home: &'a Path,
    /// The home directory, under which the pack's `outside` folders go.
    pub home: &'a Path,
    /// The commit the checkout's build was recorded at, if any.
    pub built: Option<&'a Commit>,
}

impl Trees {
    /// Replaces `tree`'s Cargo target directories with the mirror's pack nearest its checked-out
    /// commit, while every build in the tree waits ([`super::wait_until_seeded`]), and records
    /// the pack's commit as the tree's build. `Err` says why nothing was unpacked, and the tree
    /// then builds as it would have.
    pub fn unpack_cloud_pack(&self, tree: &TreeId, url: &str) -> Result<Outcome, String> {
        let checkout = self
            .path(tree)
            .ok_or_else(|| format!("tree {tree} has no path"))?;
        let _seeding = Seeding::start(checkout.clone(), tree.clone());
        let _step = crate::steps::during("unpacking the cloud build pack");
        let built = self
            .row(tree)
            .ok()
            .and_then(|row| row.built_commit)
            .and_then(|commit| Commit::new(&commit).ok());
        let rustc = rustc_version(&checkout)?;
        let outcome = unpack(&Pack {
            url: url.trim_end_matches('/'),
            checkout: &checkout,
            dirs: &self.inner.config.keep.get(),
            rustc: &rustc,
            cargo_home: &cargo_home()?,
            home: &home()?,
            built: built.as_ref(),
        })?;
        self.took(tree, &checkout, &outcome)?;
        Ok(outcome)
    }

    /// After an unpack, records the pack's commit as the tree's build and in the file beside
    /// the checkout that [`recorded`] reads, and forgets what the build manager believed the
    /// tree held.
    pub(super) fn took(
        &self,
        tree: &TreeId,
        checkout: &Path,
        outcome: &Outcome,
    ) -> Result<(), String> {
        if let Outcome::Unpacked { commit, .. } = outcome {
            self.record_seed(tree, "pack", commit);
            self.measure_build(tree, None);
            self.inner.builds.forget(tree);
            self.record_build(tree, commit)
                .map_err(|error| error.to_string())?;
            let file = record_file(checkout);
            fs::write(&file, format!("{commit}\n"))
                .map_err(|e| format!("{}: {e}", file.display()))?;
        }
        Ok(())
    }
}

/// The file beside the checkout that names the commit of the last pack unpacked into it. The
/// tree's recorded build (`built_commit`) moves on with each build, so it cannot say which
/// pack the target directories came from.
fn record_file(checkout: &Path) -> PathBuf {
    let name = checkout
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    checkout.with_file_name(format!(".{name}.cloud-pack-commit"))
}

/// The commit of the last pack unpacked into `checkout`, if one was.
pub(super) fn recorded(checkout: &Path) -> Option<Commit> {
    let text = fs::read_to_string(record_file(checkout)).ok()?;
    Commit::new(text.trim()).ok()
}

/// The file beside `checkout` that names the `CARGO_HOME` path the last unpacked pack was built
/// with, when that path is symlinked to this machine's `CARGO_HOME`.
fn cargo_home_file(checkout: &Path) -> PathBuf {
    let name = checkout
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    checkout.with_file_name(format!(".{name}.cloud-pack-cargo-home"))
}

/// The `CARGO_HOME` path builds and checks in `checkout` should pass to Cargo so registry crate
/// source paths match the unpacked pack's fingerprints, if one was recorded and still exists.
pub(crate) fn pack_cargo_home(checkout: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(cargo_home_file(checkout)).ok()?;
    let path = PathBuf::from(text.trim());
    (!path.as_os_str().is_empty() && path.exists()).then_some(path)
}

/// Points `alias` (the pack's `CARGO_HOME`) at `local` (this machine's `CARGO_HOME`) so Cargo
/// hashes the exact same registry source paths as the machine that built the pack. Returns `true`
/// when `alias` now resolves to `local`, or `false` when the alias cannot be placed (for example
/// when `alias` is already a real directory belonging to something else, or on non-Unix systems).
fn alias_cargo_home(alias: &Path, local: &Path) -> bool {
    if alias.as_os_str().is_empty() {
        return false;
    }
    if alias == local {
        return true;
    }
    #[cfg(unix)]
    {
        if fs::create_dir_all(local).is_err() {
            return false;
        }
        let target = ignite_os::paths::canonicalize(local).unwrap_or_else(|_| local.to_path_buf());
        if alias == target {
            return true;
        }
        match fs::symlink_metadata(alias) {
            Ok(meta) if meta.file_type().is_symlink() => {
                if fs::read_link(alias).is_ok_and(|existing| existing == target) {
                    return true;
                }
            }
            Ok(_) => {
                return ignite_os::paths::canonicalize(alias)
                    .is_ok_and(|existing| existing == target);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let Some(parent) = alias.parent() else {
                    return false;
                };
                if fs::create_dir_all(parent).is_err() {
                    return false;
                }
            }
            Err(_) => return false,
        }
        let Some(name) = alias.file_name().and_then(|n| n.to_str()) else {
            return false;
        };
        let partial = alias.with_file_name(format!(".{name}.ignite-{}", std::process::id()));
        let _ = fs::remove_file(&partial);
        if std::os::unix::fs::symlink(&target, &partial).is_err() {
            return false;
        }
        if fs::rename(&partial, alias).is_err() {
            let _ = fs::remove_file(&partial);
            return false;
        }
        true
    }
    #[cfg(not(unix))]
    {
        false
    }
}

/// Finds, checks and unpacks the pack for `pack.checkout`'s commit. See the module
/// documentation.
pub fn unpack(pack: &Pack) -> Result<Outcome, String> {
    let checkout = pack.checkout;
    let leased = refs::head(checkout).map_err(|e| e.to_string())?;
    let Some(found) = find(pack.url, checkout, &leased, None, &fetch)? else {
        return Ok(Outcome::Skipped(format!(
            "the mirror has no pack of {leased} or of its {ANCESTORS} first-parent ancestors"
        )));
    };
    if let Some(built) = pack.built
        && refs::is_ancestor(checkout, &found.commit, built).unwrap_or(false)
    {
        return Ok(Outcome::Skipped(format!(
            "the checkout's build, at {built}, is as new as the pack of {}",
            found.commit
        )));
    }
    let staging = staging(checkout);
    clear(&staging)?;
    let result = unpack_in(pack, &found, &staging);
    let _ = fs::remove_dir_all(&staging);
    result
}

/// [`unpack`] once a pack is found, using `staging` beside the checkout.
pub(super) fn unpack_in(pack: &Pack, found: &Found, staging: &Path) -> Result<Outcome, String> {
    let checkout = pack.checkout;
    let file = staging.join("pack.tar.zst");
    let bytes = download(pack.url, &found.parts, &file)?;
    let new = staging.join("new");
    fs::create_dir_all(&new).map_err(|e| format!("{}: {e}", new.display()))?;
    extract(&file, &new)?;
    let _ = fs::remove_file(&file);
    let text = fs::read_to_string(new.join(MANIFEST))
        .map_err(|e| format!("the pack has no readable {MANIFEST}: {e}"))?;
    let manifest: Manifest =
        serde_json::from_str(&text).map_err(|e| format!("the pack's {MANIFEST}: {e}"))?;
    if manifest.version != VERSION {
        return Ok(Outcome::Skipped(format!(
            "the pack is version {}, and this reads version {VERSION}",
            manifest.version
        )));
    }
    if manifest.commit != found.commit.as_str() {
        return Err(format!(
            "the pack named for {} says it was built at {}",
            found.commit, manifest.commit
        ));
    }
    if manifest.rustc.trim() != pack.rustc.trim() {
        return Ok(Outcome::Skipped(format!(
            "the pack was built by {}, and this checkout has {}",
            manifest.rustc.trim(),
            pack.rustc.trim()
        )));
    }
    let dirs: Vec<String> = outermost(pack.dirs)
        .into_iter()
        .filter(|dir| new.join(dir).is_dir())
        .collect();
    if dirs.is_empty() {
        return Err("the pack holds none of the checkout's target directories".to_owned());
    }
    let manifest_cargo_home = Path::new(manifest.cargo_home.trim_end_matches('/'));
    let aliased_cargo_home = alias_cargo_home(manifest_cargo_home, pack.cargo_home);
    let mut pairs = vec![path_pair(
        Path::new(manifest.root.trim_end_matches('/')),
        checkout,
    )];
    if !aliased_cargo_home {
        pairs.push(path_pair(manifest_cargo_home, pack.cargo_home));
    }
    for dir in &dirs {
        rewrite_target(&new.join(dir), &pairs).map_err(|e| format!("rewriting {dir}: {e}"))?;
    }
    // Everything git says is read before the checkout is touched.
    let times = times(checkout, &found.commit, &manifest)?;
    let outside = place_outside(pack, &manifest, &new, staging, &pairs)?;
    let old = staging.join("old");
    for dir in &dirs {
        let (from, aside) = (checkout.join(dir), old.join(dir));
        if from.exists() {
            fs::create_dir_all(aside.parent().unwrap_or(&old))
                .and_then(|()| fs::rename(&from, &aside))
                .map_err(|e| format!("moving {dir} aside: {e}"))?;
        }
    }
    for dir in &dirs {
        let to = checkout.join(dir);
        if let Some(parent) = to.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::rename(new.join(dir), &to).map_err(|e| format!("moving the pack's {dir} in: {e}"))?;
    }
    let touched = times.iter().filter(|(_, time)| time.is_none()).count();
    let now = SystemTime::now();
    for (path, time) in &times {
        set_modified(&checkout.join(path), time.unwrap_or(now))
            .map_err(|e| format!("setting the time of {path}: {e}"))?;
    }
    let cargo_home_record = cargo_home_file(checkout);
    if aliased_cargo_home {
        fs::write(
            &cargo_home_record,
            format!("{}\n", manifest_cargo_home.display()),
        )
        .map_err(|e| format!("{}: {e}", cargo_home_record.display()))?;
    } else {
        let _ = fs::remove_file(&cargo_home_record);
    }
    Ok(Outcome::Unpacked {
        commit: found.commit.clone(),
        behind: found.behind,
        bytes,
        dirs,
        touched,
        outside,
    })
}

/// Rewrites each of the manifest's `outside` folders that the pack unpacked into `new`, and
/// moves it to its path under the home directory, moving what was there into `staging`. Returns
/// the paths it filled.
fn place_outside(
    pack: &Pack,
    manifest: &Manifest,
    new: &Path,
    staging: &Path,
    pairs: &[(Vec<u8>, Vec<u8>)],
) -> Result<Vec<PathBuf>, String> {
    let checkout = ignite_os::paths::canonicalize(pack.checkout)
        .unwrap_or_else(|_| pack.checkout.to_path_buf());
    let mut placed = Vec::new();
    for entry in &manifest.outside {
        let paths = [&entry.dir, &entry.home].into_iter().chain(&entry.stamps);
        if let Some(bad) = paths.into_iter().find(|path| !relative_inside(path)) {
            return Err(format!(
                "the pack's {MANIFEST} names {bad:?} for {:?}, which is not a relative path \
                 inside its folder",
                entry.dir
            ));
        }
        let from = new.join(&entry.dir);
        if !from.is_dir() {
            continue;
        }
        let to = pack.home.join(&entry.home);
        let mut pairs = pairs.to_vec();
        pairs.push(path_pair(
            Path::new(entry.built_at.trim_end_matches('/')),
            &to,
        ));
        rewrite_target(&from, &pairs).map_err(|e| format!("rewriting {}: {e}", entry.dir))?;
        for stamp in &entry.stamps {
            fs::write(from.join(stamp), format!("{}\n", checkout.display()))
                .map_err(|e| format!("writing {stamp} in {}: {e}", entry.dir))?;
        }
        let aside = staging.join("old-outside").join(&entry.dir);
        if to.exists() {
            fs::create_dir_all(aside.parent().unwrap_or(staging))
                .and_then(|()| fs::rename(&to, &aside))
                .map_err(|e| format!("moving {} aside: {e}", to.display()))?;
        }
        if let Some(parent) = to.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Err(error) = fs::rename(&from, &to) {
            let _ = fs::rename(&aside, &to);
            return Err(format!(
                "moving the pack's {} to {}: {error}",
                entry.dir,
                to.display()
            ));
        }
        placed.push(to);
    }
    Ok(placed)
}

/// Whether `path` is a non-empty relative path with no `..`, so that it stays inside the
/// directory it is joined to.
fn relative_inside(path: &str) -> bool {
    !path.is_empty()
        && Path::new(path)
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

/// A pack the mirror holds.
#[derive(Debug)]
pub(super) struct Found {
    pub(super) commit: Commit,
    /// How many first-parent commits before the commit searched from it is.
    pub(super) behind: usize,
    /// Each part's object name and size, in order.
    parts: Vec<(String, u64)>,
}

/// The pack name of `commit`.
fn name(commit: &Commit) -> String {
    format!("cloud-target-{commit}.tar.zst")
}

/// Reads one address of the mirror, `None` when it has nothing there: [`fetch`] in the daemon,
/// a fake mirror in a test.
pub(super) type Fetch<'a> = dyn Fn(&str) -> Option<String> + 'a;

/// The pack of `from` or of its nearest first-parent ancestor, at most [`ANCESTORS`] back, that
/// the mirror at `url` holds. The search stops before `until`, so a pack found is newer than it.
pub(super) fn find(
    url: &str,
    checkout: &Path,
    from: &Commit,
    until: Option<&Commit>,
    fetch: &Fetch<'_>,
) -> Result<Option<Found>, String> {
    let commits = refs::first_parents(checkout, from, ANCESTORS + 1).map_err(|e| e.to_string())?;
    for (behind, commit) in commits.into_iter().enumerate() {
        if Some(&commit) == until {
            break;
        }
        let name = name(&commit);
        let Some(index) = fetch(&format!("{url}/{name}.parts")) else {
            continue;
        };
        let parts = parse_index(&name, &index)?;
        return Ok(Some(Found {
            commit,
            behind,
            parts,
        }));
    }
    Ok(None)
}

/// The text at `url`, or `None` when `curl` cannot fetch it.
pub fn fetch(url: &str) -> Option<String> {
    let out = Command::new("curl")
        .args(["-fsS", "--retry", "2", url])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The parts that the index of the pack `name` lists, each `<object name> <bytes>`.
fn parse_index(name: &str, index: &str) -> Result<Vec<(String, u64)>, String> {
    let prefix = format!("{name}.part-");
    let parts: Vec<(String, u64)> = index
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let (part, bytes) = line
                .trim()
                .split_once(' ')
                .ok_or_else(|| format!("the index of {name} has the line {line:?}"))?;
            let ok = part.strip_prefix(&prefix).is_some_and(|rest| {
                !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric())
            });
            if !ok {
                return Err(format!("the index of {name} names the part {part:?}"));
            }
            let bytes = bytes
                .trim()
                .parse()
                .map_err(|_| format!("the index of {name} gives {part} the size {bytes:?}"))?;
            Ok((part.to_owned(), bytes))
        })
        .collect::<Result<_, _>>()?;
    if parts.is_empty() {
        return Err(format!("the index of {name} lists no parts"));
    }
    Ok(parts)
}

/// Downloads `parts` from `url` in parallel and joins them, in order, into `file`. Returns its
/// size.
fn download(url: &str, parts: &[(String, u64)], file: &Path) -> Result<u64, String> {
    let dir = file.parent().unwrap_or(Path::new("."));
    let spawned: Vec<(PathBuf, u64, std::io::Result<Child>)> = parts
        .iter()
        .map(|(part, bytes)| {
            let to = dir.join(part);
            let child = Command::new("curl")
                .args(["-fsS", "--retry", "2", "-o"])
                .arg(&to)
                .arg(format!("{url}/{part}"))
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn();
            (to, *bytes, child)
        })
        .collect();
    let mut failures = Vec::new();
    let mut downloaded = Vec::new();
    for (to, bytes, child) in spawned {
        let named = to
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        match child.and_then(Child::wait_with_output) {
            Ok(out) if out.status.success() => {
                let got = fs::metadata(&to).map_or(0, |m| m.len());
                if got == bytes {
                    downloaded.push(to);
                } else {
                    failures.push(format!("{named} is {got} bytes, not {bytes}"));
                }
            }
            Ok(out) => failures.push(format!(
                "{named}: curl {}: {}",
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            )),
            Err(error) => failures.push(format!("{named}: curl: {error}")),
        }
    }
    if !failures.is_empty() {
        return Err(format!("downloading the pack: {}", failures.join("; ")));
    }
    let mut out = fs::File::create(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut total = 0;
    for part in downloaded {
        let mut input = fs::File::open(&part).map_err(|e| format!("{}: {e}", part.display()))?;
        total += std::io::copy(&mut input, &mut out).map_err(|e| format!("joining parts: {e}"))?;
        let _ = fs::remove_file(&part);
    }
    Ok(total)
}

/// Unpacks the `zstd` tar `file` into `into`, as `zstd -d | tar -x`.
fn extract(file: &Path, into: &Path) -> Result<(), String> {
    let mut zstd = Command::new("zstd")
        .args(["-d", "-c", "-q"])
        .arg(file)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("zstd: {e}"))?;
    let stdout = zstd.stdout.take().ok_or("zstd gave no output")?;
    let tar = Command::new("tar")
        .args(["-x", "-f", "-", "-C"])
        .arg(into)
        .stdin(stdout)
        .output()
        .map_err(|e| format!("tar: {e}"))?;
    let mut zstd_err = String::new();
    if let Some(mut stderr) = zstd.stderr.take() {
        let _ = stderr.read_to_string(&mut zstd_err);
    }
    let zstd_status = zstd.wait().map_err(|e| format!("zstd: {e}"))?;
    if !zstd_status.success() {
        return Err(format!("zstd {zstd_status}: {}", zstd_err.trim()));
    }
    if !tar.status.success() {
        return Err(format!(
            "tar {}: {}",
            tar.status,
            String::from_utf8_lossy(&tar.stderr).trim()
        ));
    }
    Ok(())
}

/// The time each path of the checkout gets, relative to the checkout: the pack's recorded time,
/// or `None` for the present time. See the module documentation for which is which.
fn times(
    checkout: &Path,
    built: &Commit,
    manifest: &Manifest,
) -> Result<Vec<(String, Option<SystemTime>)>, String> {
    let git = |e: ignite_core::traits::Error| e.to_string();
    let leased = refs::head(checkout).map_err(git)?;
    let uncommitted = changed::uncommitted(checkout).map_err(git)?;
    let mut differing: HashSet<String> = changed::between(checkout, built, &leased)
        .map_err(git)?
        .into_iter()
        .collect();
    differing.extend(uncommitted.iter().cloned());
    let recorded: std::collections::HashMap<&str, u64> = manifest
        .times
        .iter()
        .map(|(path, nanos)| (normal(path), *nanos))
        .collect();
    let at = |nanos: u64| UNIX_EPOCH + Duration::from_nanos(nanos);
    // An entry added to or deleted from a directory changes that directory's time, and that of
    // each directory above it up to one that both the pack and the checkout have.
    let mut moved = HashSet::new();
    let added_or_deleted = changed::added_or_deleted(checkout, built, &leased).map_err(git)?;
    for path in added_or_deleted.iter().chain(&uncommitted) {
        let mut dir = parent(path);
        loop {
            moved.insert(dir.to_owned());
            if dir.is_empty() || (recorded.contains_key(dir) && checkout.join(dir).is_dir()) {
                break;
            }
            dir = parent(dir);
        }
    }
    let mut times = Vec::new();
    let mut files = HashSet::new();
    for file in tracked::files(checkout).map_err(git)? {
        match fs::symlink_metadata(checkout.join(&file)) {
            Ok(meta) if meta.is_file() => {}
            _ => continue,
        }
        let time = match recorded.get(file.as_str()) {
            Some(nanos) if !differing.contains(&file) => Some(at(*nanos)),
            _ => None,
        };
        files.insert(file.clone());
        times.push((file, time));
    }
    for (path, nanos) in &manifest.times {
        let path = normal(path);
        if files.contains(path) {
            continue;
        }
        let full = checkout.join(path);
        match fs::symlink_metadata(&full) {
            Ok(meta) if meta.is_dir() => {}
            _ => continue,
        }
        let time = (!moved.contains(path)).then(|| at(*nanos));
        times.push((path.to_owned(), time));
    }
    Ok(times)
}

/// `path` with no leading `./` or trailing `/`, and the root as the empty path.
fn normal(path: &str) -> &str {
    let path = path.trim_end_matches('/');
    let path = path.strip_prefix("./").unwrap_or(path);
    if path == "." { "" } else { path }
}

/// The directory holding `path`, the root being the empty path.
fn parent(path: &str) -> &str {
    path.rfind('/').map_or("", |at| &path[..at])
}

/// The directories of `dirs` that lie inside no other of them.
fn outermost(dirs: &[String]) -> Vec<String> {
    dirs.iter()
        .filter(|dir| {
            !dirs
                .iter()
                .any(|outer| outer != *dir && dir.starts_with(&format!("{outer}/")))
        })
        .cloned()
        .collect()
}

/// The directory beside the checkout where a pack is downloaded and unpacked: on the same
/// volume, so the unpacked directories move in by rename, and outside the worktree.
pub(super) fn staging(checkout: &Path) -> PathBuf {
    let name = checkout
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    checkout.with_file_name(format!(".{name}.cloud-pack"))
}

/// Empties `staging`, which a process killed during an earlier unpack may have left full.
pub(super) fn clear(staging: &Path) -> Result<(), String> {
    match fs::remove_dir_all(staging) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            return Err(format!("{}: {error}", staging.display()));
        }
        _ => {}
    }
    fs::create_dir_all(staging).map_err(|e| format!("{}: {e}", staging.display()))
}

/// `rustc -V` in the checkout, whose toolchain file may choose the compiler.
pub(super) fn rustc_version(checkout: &Path) -> Result<String, String> {
    let out = Command::new("rustc")
        .arg("-V")
        .current_dir(checkout)
        .output()
        .map_err(|e| format!("rustc -V: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "rustc -V: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// This machine's `CARGO_HOME`: the variable, or `.cargo` in the home directory.
pub(super) fn cargo_home() -> Result<PathBuf, String> {
    if let Some(home) = std::env::var_os("CARGO_HOME").filter(|h| !h.is_empty()) {
        return Ok(PathBuf::from(home));
    }
    Ok(home()?.join(".cargo"))
}

/// The home directory: `HOME`, or `USERPROFILE` on Windows.
pub(super) fn home() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "neither HOME nor USERPROFILE is set".to_owned())
}

#[path = "seed_repack.rs"]
mod repack;

#[cfg(test)]
#[path = "seed_pack_tests.rs"]
mod tests;
