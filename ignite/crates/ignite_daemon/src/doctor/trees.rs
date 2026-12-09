//! `doctor`'s findings about the build trees: which trees exist, which
//! directories under the trees folder are not Ignite's, and where build output uses disk.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ignite_core::capacity::BYTES_PER_GB;
use ignite_core::fleet::TreeSettings;
use ignite_core::ids::Commit;
use ignite_core::traits::Result;
use ignite_os::system::DiskSpace;

use crate::trees::{BuildSlots, ceiling_bytes, slot_count};

use super::{DoctorInput, Finding, Host, StatusSection};

/// One build tree, as the daemon knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeInfo {
    pub name: String,
    pub path: PathBuf,
    pub head: Option<Commit>,
}

/// The build trees that exist.
pub trait TreeSource: Send + Sync {
    fn trees(&self) -> Result<Vec<TreeInfo>>;

    /// The names of the directories directly under the trees folder, hidden ones left out,
    /// whether or not git knows them as trees.
    fn directories(&self) -> Vec<String> {
        Vec::new()
    }

    fn stray_builds(&self) -> Result<Vec<PathBuf>> {
        Ok(Vec::new())
    }

    fn shared_volume(&self) -> bool {
        false
    }

    /// The worktrees whose `.git` file no longer leads back into the repository's git
    /// directory, so every git command in them fails.
    fn broken_links(&self) -> Result<Vec<PathBuf>> {
        Ok(Vec::new())
    }
}

/// The trees git has registered under the repository's tree directory. A tree whose directory
/// was deleted is still registered until `git worktree prune`, which is how `doctor` finds it.
pub struct GitTrees {
    pub repo: PathBuf,
    pub dir: PathBuf,
    /// Worktrees that Ignite itself keeps builds in, such as the daemon's update tree, which
    /// `stray_builds` leaves out.
    pub own: Vec<PathBuf>,
}

impl TreeSource for GitTrees {
    fn trees(&self) -> Result<Vec<TreeInfo>> {
        Ok(ignite_git::worktree::list(&self.repo)?
            .into_iter()
            .filter(|tree| tree.path.starts_with(&self.dir))
            .map(|tree| TreeInfo {
                name: tree
                    .path
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
                path: tree.path,
                head: tree.head,
            })
            .collect())
    }

    fn stray_builds(&self) -> Result<Vec<PathBuf>> {
        let path_on_disk =
            |path: &Path| ignite_os::paths::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        let main = path_on_disk(&self.repo);
        let root = path_on_disk(&self.dir);
        let own: BTreeSet<_> = self.own.iter().map(|path| path_on_disk(path)).collect();
        let worktrees: BTreeSet<_> = ignite_git::worktree::list(&self.repo)?
            .iter()
            .map(|tree| path_on_disk(&tree.path))
            .collect();
        let mut builds = Vec::new();
        for tree in &worktrees {
            if tree != &main && !tree.starts_with(&root) && !own.contains(tree) {
                cargo_targets(tree, &root, &worktrees, &mut builds);
            }
        }
        builds.sort();
        Ok(builds)
    }

    #[cfg(target_os = "macos")]
    fn shared_volume(&self) -> bool {
        crate::trees::volumes::mac_volume_is_shared(&self.dir)
    }

    /// Moving the main checkout (`mv ~/old ~/new`) leaves each worktree's `.git` file naming
    /// `gitdir: ~/old/.git/worktrees/<name>`. `git worktree list` in the moved checkout still
    /// lists those trees, because the checkout's own records name the trees' paths, which did
    /// not move; only commands run inside a tree fail. A tree whose directory is gone is
    /// reported as missing instead.
    fn broken_links(&self) -> Result<Vec<PathBuf>> {
        let path_on_disk =
            |path: &Path| ignite_os::paths::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        let main = path_on_disk(&self.repo);
        let git_dir = path_on_disk(&self.repo.join(".git"));
        let mut broken = Vec::new();
        for tree in ignite_git::worktree::list(&self.repo)? {
            if path_on_disk(&tree.path) == main || !tree.path.is_dir() {
                continue;
            }
            let leads_home = linked_git_dir(&tree.path)
                .and_then(|dir| ignite_os::paths::canonicalize(&dir).ok())
                .is_some_and(|dir| dir.starts_with(&git_dir));
            if !leads_home {
                broken.push(tree.path);
            }
        }
        broken.sort();
        Ok(broken)
    }

    fn directories(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| !name.starts_with('.'))
            .collect()
    }
}

/// The directory a worktree's `.git` file names on its `gitdir:` line, resolved against the
/// tree when git wrote it as a relative path.
fn linked_git_dir(tree: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(tree.join(".git")).ok()?;
    let named = text.lines().find_map(|line| line.strip_prefix("gitdir:"))?;
    Some(tree.join(named.trim()))
}

/// Check only registered git worktrees. Symlinks, nested worktrees, and the managed root
/// are not traversed. Once a Cargo target is found there is no need to walk its outputs.
fn cargo_targets(
    tree: &Path,
    managed_root: &Path,
    worktrees: &BTreeSet<PathBuf>,
    builds: &mut Vec<PathBuf>,
) {
    let mut pending = vec![tree.to_owned()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !entry.file_type().is_ok_and(|kind| kind.is_dir())
                || entry.file_name() == ".git"
                || path == managed_root
                || worktrees.contains(&path)
            {
                continue;
            }
            if entry.file_name() == "target" && is_cargo_target(&path) {
                builds.push(path);
            } else {
                pending.push(path);
            }
        }
    }
}

fn is_cargo_target(path: &Path) -> bool {
    path.join(".rustc_info.json").is_file()
        || fs::read_dir(path).is_ok_and(|entries| {
            entries.flatten().any(|entry| {
                entry.file_type().is_ok_and(|kind| kind.is_dir())
                    && (entry.path().join(".fingerprint").is_dir()
                        || fs::read_dir(entry.path()).is_ok_and(|profiles| {
                            profiles
                                .flatten()
                                .any(|profile| profile.path().join(".fingerprint").is_dir())
                        }))
            })
        })
}

/// Status reads the current root when requested, including after a fleet edit.
pub struct LiveGitTrees(pub crate::trees::Trees);

impl TreeSource for LiveGitTrees {
    fn trees(&self) -> Result<Vec<TreeInfo>> {
        self.source().trees()
    }

    fn directories(&self) -> Vec<String> {
        self.source().directories()
    }
}

impl LiveGitTrees {
    fn source(&self) -> GitTrees {
        GitTrees {
            repo: self.0.config().repo.clone(),
            dir: self.0.root(),
            own: Vec::new(),
        }
    }
}

/// The names Ignite uses under the build tree directory.
fn managed_tree(name: &str, landing_trees: u32) -> bool {
    crate::trees::ticket_tree_number(name).is_some()
        || (1..=landing_trees).any(|n| name == format!("landing-{n}"))
}

/// The trees on disk, with missing paths and foreign directories reported separately.
pub struct TreesSection {
    pub source: Arc<dyn TreeSource>,
    pub landing_trees: u32,
    pub host: Arc<dyn Host + Send + Sync>,
}

impl StatusSection for TreesSection {
    fn title(&self) -> &'static str {
        "trees"
    }

    fn lines(&self) -> Vec<String> {
        match self.source.trees() {
            Err(error) => vec![format!("cannot list trees: {error}")],
            Ok(trees) => {
                let known: Vec<&TreeInfo> = trees
                    .iter()
                    .filter(|t| managed_tree(&t.name, self.landing_trees))
                    .collect();
                // Directories git does not know as trees are named too.
                let extra: BTreeSet<String> = trees
                    .iter()
                    .map(|t| t.name.clone())
                    .chain(self.source.directories())
                    .filter(|name| !managed_tree(name, self.landing_trees))
                    .collect();
                let missing: Vec<&TreeInfo> = known
                    .iter()
                    .copied()
                    .filter(|t| !self.host.path_exists(&t.path))
                    .collect();
                let mut lines = vec![present_count(known.len() - missing.len())];
                lines.extend(
                    missing
                        .iter()
                        .map(|t| format!("{}: directory is missing", t.name)),
                );
                if !extra.is_empty() {
                    let names: Vec<&str> = extra.iter().map(String::as_str).collect();
                    lines.push(format!("outside Ignite's tree names: {}", names.join(", ")));
                }
                lines
            }
        }
    }
}

fn present_count(present: usize) -> String {
    let trees = if present == 1 { "tree" } else { "trees" };
    format!("{present} {trees} present")
}

pub(super) fn findings(input: &DoctorInput, landing_trees: u32, findings: &mut Vec<Finding>) {
    let default = input.repo.join(&input.config.repository.trees);
    let dir = input
        .fleet
        .as_ref()
        .map_or_else(|| default.clone(), |notice| notice.trees.root(&default));
    if let Some(root) = input
        .fleet
        .as_ref()
        .and_then(|notice| notice.trees.unusable_root())
    {
        findings.push(Finding::warning(
            "trees",
            format!(
                "the fleet's trees root {root} is not an absolute path on this machine's \
                 operating system, so the trees are in {}.",
                dir.display()
            ),
            "set it with `ignite fleet machine <name> --trees-root <absolute path>`, or \
             `--trees-root default`",
        ));
    }
    volume_findings(input.trees, &dir, findings);
    let restart = "restart the daemon, which creates the trees it is missing";
    if !input.host.path_exists(&dir) {
        findings.push(Finding::problem(
            "trees",
            format!("the tree directory {} is missing.", dir.display()),
            restart,
        ));
        return;
    }
    match input.trees.trees() {
        Err(error) => findings.push(Finding::problem(
            "trees",
            format!("cannot list the trees: {error}."),
            format!(
                "run `git worktree list` in {} and fix what it reports",
                input.repo.display()
            ),
        )),
        Ok(trees) => {
            // Other directories are reported separately from Ignite's registered trees.
            let foreign: BTreeSet<String> = trees
                .iter()
                .map(|t| t.name.clone())
                .chain(input.trees.directories())
                .filter(|name| !managed_tree(name, landing_trees))
                .collect();
            if !foreign.is_empty() {
                let names: Vec<&str> = foreign.iter().map(String::as_str).collect();
                findings.push(Finding::warning(
                    "trees",
                    format!(
                        "{} holds directories that are outside Ignite's tree names: {}.",
                        dir.display(),
                        names.join(", ")
                    ),
                    "remove them, or move them out of the tree directory if they are wanted \
                     (`git worktree remove` for a worktree)",
                ));
            }
            let trees: Vec<TreeInfo> = trees
                .into_iter()
                .filter(|t| managed_tree(&t.name, landing_trees))
                .collect();
            let mut missing = 0;
            for tree in &trees {
                if !input.host.path_exists(&tree.path) {
                    missing += 1;
                    findings.push(Finding::problem(
                        &tree.name,
                        format!("the tree directory {} is missing.", tree.path.display()),
                        format!(
                            "run `git worktree prune` in {}, then {restart}",
                            input.repo.display()
                        ),
                    ));
                }
            }
            let present = trees.len() - missing;
            if missing == 0 {
                findings.push(Finding::ok("trees", format!("{}.", present_count(present))));
            }
        }
    }

    let probe = std::iter::successors(Some(dir.as_path()), |p| p.parent())
        .find(|p| input.host.path_exists(p))
        .unwrap_or(&dir);
    let disk = input.host.disk_space(probe);
    let settings = input
        .fleet
        .as_ref()
        .map_or_else(TreeSettings::default, |notice| notice.trees.clone());
    findings.push(disk_finding(disk, &settings, input.build_slots));
}

fn volume_findings(trees: &dyn TreeSource, dir: &Path, findings: &mut Vec<Finding>) {
    if trees.shared_volume() {
        findings.push(Finding::warning(
            "trees",
            format!(
                "the volume holding {} also holds other files.",
                dir.display()
            ),
            "run `ignite trees volume --size-gb <n>` to create a dedicated APFS volume",
        ));
    }
    match trees.broken_links() {
        Ok(broken) => {
            for path in broken {
                findings.push(Finding::problem(
                    "trees",
                    format!(
                        "the worktree {} does not lead back to this repository: its .git file \
                         names a git directory that is gone or elsewhere, as after the main \
                         checkout moves.",
                        path.display()
                    ),
                    "run `git worktree repair <tree>` in the main checkout for each tree it names",
                ));
            }
        }
        Err(error) => findings.push(Finding::problem(
            "trees",
            format!("cannot check the worktrees' links to the repository: {error}."),
            "check `git worktree list`",
        )),
    }
    match trees.stray_builds() {
        Ok(builds) => {
            for path in builds {
                findings.push(Finding::warning(
                    "disk",
                    format!("Cargo build outside the managed trees: {}.", path.display()),
                    "remove the build directory when the worktree no longer needs it",
                ));
            }
        }
        Err(error) => findings.push(Finding::warning(
            "disk",
            format!("cannot look for Cargo builds outside the managed trees: {error}."),
            "check `git worktree list`",
        )),
    }
}

fn disk_finding(
    disk: Option<DiskSpace>,
    settings: &TreeSettings,
    slots: Option<BuildSlots>,
) -> Finding {
    let Some(disk) = disk else {
        return Finding::problem(
            "disk",
            "cannot read the volume size and available space.",
            "check that the volume holding the tree directory is mounted",
        );
    };
    let slots = slots.map_or_else(
        || {
            format!(
                "{} build slots, free slots unknown",
                slot_count(settings, Some(disk))
            )
        },
        |slots| slots.to_string(),
    );
    let free = disk.available / BYTES_PER_GB;
    let ceiling = ceiling_bytes(settings);
    if disk.available < ceiling / 2 {
        Finding::problem(
            "disk",
            format!(
                "{free} GB free, under half the tree ceiling of {} GB. {slots}.",
                ceiling / BYTES_PER_GB
            ),
            "free space on the volume holding the trees so builds can start",
        )
    } else {
        Finding::ok(
            "disk",
            format!(
                "{free} GB free, {} GB tree ceiling, {slots}.",
                ceiling / BYTES_PER_GB
            ),
        )
    }
}
