//! Check manifests: the check families and build products a repository declares.
//!
//! Each file in `repository.checks` declares families (groups of checks run by one command)
//! and products (builds those checks need). The file's stem is the family's group.
//! This module parses text and reports errors with the file and key.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::Os;

/// Whether a family's checks verify commits or search for new bugs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Gives the same answer for the same tree; a failure blames a commit and may block landing.
    Regression,
    /// Searches at random; a failure is a newly found bug and never blocks anything.
    Exploration,
}

/// The earliest place a family's checks may be chosen by score (docs/ignite.md, "Where
/// regression checks run"). A check that something forces, such as an edit to its own file, the
/// ticket that fixes its regression or the always set, runs wherever it is forced, whatever the
/// stage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stage {
    /// In the landing gate, when its score and the gate's budget allow, else at the tip.
    #[default]
    Gate,
    /// Never chosen by score in the landing gate; in tip verification within the tip's budget,
    /// before `master` moves.
    Tip,
    /// Never chosen by score in the landing gate, and in tip verification only after `master`
    /// moves.
    AfterMaster,
}

/// How a family's results are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Adapter {
    /// cargo-nextest's own machine-readable output.
    Nextest,
    /// One JSON line per check, written to the file named by `IGNITE_RESULTS`.
    Jsonl,
}

/// Where a check must pass.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Platforms {
    /// `"any"`: one pass on any operating system is enough.
    Any(AnyPlatform),
    /// A pass is needed on each operating system named.
    Each(Vec<Os>),
    /// `{ any_of = [...] }`: one pass on any one of the operating systems named. The first is the
    /// family's home platform, the only one tip verification runs it on. Dispatch offers its
    /// tickets to machines of every listed system, and a landing gate on any of them runs it
    /// when the change touches its `dispatch_paths`.
    #[serde(with = "any_of_table")]
    AnyOf(Vec<Os>),
}

/// The `{ any_of = [...] }` table of [`Platforms::AnyOf`].
mod any_of_table {
    use super::Os;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Table<T> {
        any_of: T,
    }

    pub fn serialize<S: Serializer>(list: &[Os], serializer: S) -> Result<S::Ok, S::Error> {
        Table { any_of: list }.serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Os>, D::Error> {
        Table::<Vec<Os>>::deserialize(deserializer).map(|table| table.any_of)
    }
}

/// The literal string `any`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnyPlatform {
    Any,
}

impl Platforms {
    /// Whether the family runs on this operating system.
    pub fn supports(&self, os: Os) -> bool {
        match self {
            Self::Any(_) => true,
            Self::Each(systems) | Self::AnyOf(systems) => systems.contains(&os),
        }
    }

    /// The operating systems tip verification needs a pass on, before `defer_platforms`: each
    /// one named by `Each`, the home platform of `AnyOf`, and `None` for `Any`, whose pass on
    /// any system is enough.
    pub fn tip_platforms(&self) -> Option<&[Os]> {
        match self {
            Self::Any(_) => None,
            Self::Each(systems) => Some(systems),
            Self::AnyOf(systems) => Some(systems.get(..1).unwrap_or_default()),
        }
    }

    /// Whether a landing gate leaves this family out unless the change touches its
    /// `dispatch_paths`: true for `AnyOf`, so that a machine that is not its home platform
    /// does not run it for every change to its inputs.
    pub fn gated_by_dispatch_paths(&self) -> bool {
        matches!(self, Self::AnyOf(_))
    }

    /// Whether one pass on any operating system is enough.
    pub fn is_any(&self) -> bool {
        matches!(self, Platforms::Any(_))
    }
}

/// One entry of an `inputs` list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum InputPattern {
    /// A file, a directory or a glob, relative to the checkout's root.
    Path(String),
    /// `crate:<package>`: the package with every workspace package it depends on.
    Crate(String),
    /// `crate-lib:<package>`: the package with every non-dev workspace package it depends on,
    /// excluding `tests/`, `benches/` and `examples/`.
    CrateLib(String),
    /// `crate-closure`: the same as `crate:<package>`, computed per test from the package that
    /// holds it.
    CrateClosure,
}

impl From<String> for InputPattern {
    fn from(text: String) -> Self {
        if text == "crate-closure" {
            InputPattern::CrateClosure
        } else if let Some(package) = text.strip_prefix("crate:") {
            InputPattern::Crate(package.to_owned())
        } else if let Some(package) = text.strip_prefix("crate-lib:") {
            InputPattern::CrateLib(package.to_owned())
        } else {
            InputPattern::Path(text)
        }
    }
}

impl From<InputPattern> for String {
    fn from(pattern: InputPattern) -> String {
        match pattern {
            InputPattern::Path(path) => path,
            InputPattern::Crate(package) => format!("crate:{package}"),
            InputPattern::CrateLib(package) => format!("crate-lib:{package}"),
            InputPattern::CrateClosure => "crate-closure".to_owned(),
        }
    }
}

/// A `[family.<name>]` table.
// Each flag is a separate key a manifest sets on its own; no two of them form a state.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Family {
    pub kind: Kind,
    pub adapter: Adapter,
    pub platforms: Platforms,
    /// Platforms that verify this family after master moves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub defer_platforms: Vec<Os>,
    /// A JSONL regression check's digest identifies the current calibration. Results are
    /// scoped to the registered verifier, and each required OS supplies its own listing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub machine_relative: bool,
    /// Build products that must be current before the checks run.
    #[serde(default)]
    pub needs: Vec<String>,
    /// The products that must be current before `list` runs, when that is fewer than `needs`
    /// (a `list` that reads no build output). Without it, `list` waits for all of `needs`.
    #[serde(default)]
    pub list_needs: Option<Vec<String>>,
    /// Shared resources the checks hold while they run.
    #[serde(default)]
    pub resources: Vec<String>,
    /// Let `list` run without these resources when it only reads the checkout or build outputs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub list_without_resources: bool,
    /// The `run` command rereads the file `IGNITE_CORES_FILE` names while it runs and starts
    /// more threads as its grant grows, so the scheduler gives it cores as they free up.
    #[serde(default)]
    pub grows: bool,
    /// The cores a `run` command asks for, when fewer than the machine's usual share would be
    /// used: a family whose work runs elsewhere, such as in a virtual machine, and whose own
    /// process only waits for it.
    #[serde(default)]
    pub cores: Option<u32>,
    /// Prints the family's checks, each with any inputs of its own.
    pub list: Option<String>,
    /// Runs the checks named in `{checks}`.
    pub run: Option<String>,
    /// An exploration family's source of new checks: prints, in the format of `list`, checks
    /// that this command has never printed before, such as scenarios from unplayed seeds.
    pub next: Option<String>,
    pub inputs: Vec<InputPattern>,
    /// Repository paths or globs that require this family for ordinary ticket dispatch.
    /// When omitted, dispatch uses the path patterns from `inputs`, `package_inputs`, and
    /// `digest_inputs`. An empty list opts out of path-based dispatch for this family.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dispatch_paths: Option<Vec<String>>,
    /// Extra inputs of one package's checks, by package name: what that package's tests read
    /// beyond `inputs`, such as the card files a code generator's tests walk. Only the checks
    /// that package holds hash them, so the family's other checks keep their cached results
    /// when these files change.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub package_inputs: BTreeMap<String, Vec<InputPattern>>,
    /// Files beyond the family and product inputs that fully determine an ordinary listing's
    /// digests. Declaring them lets Ignite cache the listing and use it to scope the gate.
    ///
    /// A listed check that carries a `digest` does not hash these files when it only inherits
    /// them from the inputs of a product in `needs`: its digest says what of them it depends
    /// on. A product input that resolves to a directory holding both these files and others is
    /// hashed by the largest paths below it that hold none of these files. The product's build
    /// and the family's listing still hash them, as do checks without a digest and the
    /// family's `inputs`, `package_inputs` and each check's own inputs where they name them.
    /// A `crate:` or `crate-lib:` pattern stands for the paths it resolves to, so a family can
    /// name the same crates as the product its digests come from. The default trigger of
    /// `digest_changes_run_in_gate` reads only the path patterns.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub digest_inputs: Vec<InputPattern>,
    /// Every input a check of this `jsonl` family may print of its own, each exactly as its
    /// list line writes it. A gate whose tree has no kept listing of the family then judges it
    /// by these and its declared inputs, as it judges a family with a kept listing by what its
    /// checks printed, instead of listing it to find out. A listed check that prints an input
    /// not named here is refused, so the declaration cannot fall behind the `list` command.
    /// A gate that judges the family this way does not keep it in scope for a check named
    /// after a file the change edits, so a family whose checks are named after files leaves
    /// this empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub check_inputs: Vec<String>,
    /// A check whose own inputs (the `inputs` of its list line) the change adds, edits or
    /// deletes runs in the landing gate, whatever its record and the budget. Its record was
    /// earned on other inputs: a random scenario lists the card files it draws, and one that
    /// draws a card the change adds plays a position no run has seen.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own_inputs_run_in_gate: bool,
    /// Paths that force named checks into the landing gate, keyed by a prefix of the check's
    /// name. A check whose name starts with a key runs in the gate, whatever its record and the
    /// budget, when the change adds, edits or deletes a path matching one of the key's
    /// patterns. It narrows `own_inputs_run_in_gate` to a few checks of a family whose other
    /// checks must keep their scores.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub gate_inputs: BTreeMap<String, Vec<String>>,
    /// A check whose `digest` differs from the base commit's listing runs in the landing gate,
    /// outside the budget, and requires passing results on every non-deferred platform of its
    /// family. Requires `adapter = "jsonl"` and non-empty `digest_inputs`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub digest_changes_run_in_gate: bool,
    /// Check-name globs mapped to paths that trigger digest comparison for those checks.
    /// When set, these replace the default trigger from `digest_inputs`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub digest_gate_inputs: BTreeMap<String, Vec<String>>,
    /// Blocks every landing its inputs touch.
    #[serde(default)]
    pub always: bool,
    /// Path patterns that narrow `always`. On changes that match none of the patterns, the
    /// gate scores these checks like any others.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub always_when: Vec<String>,
    /// The family's checks fail when the code does not compile or type-check. A tip round runs
    /// these build checks first, moves the green branch once they pass, and may revert the
    /// landing that made one of them fail.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub builds: bool,
    /// What the family's `list` prints cannot depend on the comments in a Rust file, as with
    /// test names or what a compiled program does. Its listing hash and the hash of its
    /// listing's sources then cover each `.rs` file by its code without comments, so a change
    /// that edits only comments keeps its kept listing and builds nothing to list. The checks'
    /// own hashes still cover every file whole.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub listing_ignores_comments: bool,
    /// For nextest, use Cargo configuration and observed compile inputs to decide which
    /// packages to relist. Declared family and package inputs still scope and key test runs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub listing_uses_compile_inputs: bool,
    /// The family's `run` command checks the whole family or workspace regardless of how many
    /// `{checks}` are named (such as `cargo clippy --workspace`), so splitting its checks into
    /// multiple tip batches repeats the entire command once per batch without saving work.
    /// Tip verification runs all of the family's checks in one claimable batch (`0`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub single_batch: bool,
    /// The claim length, in CPU seconds of recorded cost, that tip verification cuts this
    /// family's batches by, in place of `tip.claim_seconds`. A family whose command pays a large
    /// start-up (such as two JVMs loading card databases) sets a longer one, so that a round
    /// runs its checks in fewer, larger commands. The hub still takes the family's measured
    /// start-up out of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip_claim_seconds: Option<u32>,
    /// The most checks of this family that one `ignite test` runs unless it is given `--all`.
    /// Names that select more are refused before anything runs, with how to narrow them. In
    /// the week to 2026-12-06, agents' `ignite test client-interface:` (every one of about
    /// 112,000 interface checks) cost 3,000 to 34,000 CPU-seconds a run, and such runs were
    /// over half of the CPU agents spent on that family on one machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_limit: Option<usize>,
    /// The earliest place the family's checks may be chosen by score. A family whose checks
    /// cost far more than they catch, or that waits on a shared resource such as one benchmark
    /// virtual machine, sets `"tip"` or `"after-master"` so that landings stop paying for it.
    #[serde(default, skip_serializing_if = "is_gate")]
    pub stage: Stage,
    /// What the family should cost, for reporting only: the gate and the tip round name a family
    /// that spent past it, and never refuse anything for it (see `crate::family_budget`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<crate::family_budget::FamilyBudget>,
}

// `skip_serializing_if` passes the field by reference.
#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_gate(stage: &Stage) -> bool {
    *stage == Stage::Gate
}

impl Family {
    /// Whether a landing gate may consider this family for a change to `changed`. A family
    /// whose `platforms` is `{ any_of = [...] }` is considered only when the change touches
    /// one of its `dispatch_paths` (never, when it has none): its inputs alone would make a
    /// gate on every listed system run it, such as a cross-build for another system on a Mac
    /// for every change to the client. Every other family is always considered, and the gate
    /// then decides from its inputs.
    pub fn gate_admits(&self, changed: &[String]) -> bool {
        !self.platforms.gated_by_dispatch_paths()
            || self.dispatch_paths.as_ref().is_some_and(|patterns| {
                changed.iter().any(|path| {
                    patterns
                        .iter()
                        .any(|pattern| crate::inputs::path_matches(pattern, path))
                })
            })
    }

    /// Whether the family is in the always set for a change to `changed`: `always`, narrowed by
    /// `always_when` when that names any paths.
    pub fn always_for(&self, changed: &[String]) -> bool {
        self.always
            && (self.always_when.is_empty()
                || changed.iter().any(|path| {
                    self.always_when
                        .iter()
                        .any(|pattern| crate::inputs::path_matches(pattern, path))
                }))
    }

    /// The check-name prefixes in `gate_inputs` whose paths `changed` touches: a check whose
    /// name starts with one of them runs in the gate. The gate finds these once per family and
    /// then tests each check's name against them, rather than matching the changed paths again
    /// for every check.
    pub fn touched_gate_inputs(&self, changed: &[String]) -> Vec<&str> {
        self.gate_inputs
            .iter()
            .filter(|(_, patterns)| {
                changed.iter().any(|path| {
                    patterns
                        .iter()
                        .any(|pattern| crate::inputs::path_matches(pattern, path))
                })
            })
            .map(|(prefix, _)| prefix.as_str())
            .collect()
    }

    /// The family's extra inputs for the checks of `package`, from `package_inputs`; none for a
    /// check that belongs to no package.
    pub fn package_patterns(&self, package: Option<&str>) -> &[InputPattern] {
        package
            .and_then(|name| self.package_inputs.get(name))
            .map_or(&[], Vec::as_slice)
    }

    /// Check-name globs for the digest comparison triggered by `changed`.
    pub fn digest_gate_patterns(&self, changed: &[String]) -> Vec<&str> {
        if !self.digest_changes_run_in_gate {
            return Vec::new();
        }
        let touched = |pattern: &str| {
            changed
                .iter()
                .any(|path| crate::inputs::path_matches(pattern, path))
        };
        if !self.digest_gate_inputs.is_empty() {
            return self
                .digest_gate_inputs
                .iter()
                .filter(|(_, paths)| paths.iter().any(|path| touched(path)))
                .map(|(check, _)| check.as_str())
                .collect();
        }
        if self
            .digest_inputs
            .iter()
            .any(|pattern| matches!(pattern, InputPattern::Path(glob) if touched(glob)))
        {
            return vec!["**"];
        }
        Vec::new()
    }

    /// The platforms on which this family's checks must pass: its named `platforms` minus
    /// `defer_platforms` ([`Platforms::tip_platforms`]). Empty for `Platforms::Any`.
    pub fn required_platforms(&self) -> Vec<Os> {
        self.platforms
            .tip_platforms()
            .unwrap_or_default()
            .iter()
            .copied()
            .filter(|os| !self.defer_platforms.contains(os))
            .collect()
    }
}

/// A `[product.<name>]` table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Product {
    /// The build command; `{packages}` stands for the packages the caller needs.
    pub build: String,
    /// The directory the command runs in, relative to the checkout's root.
    pub dir: Option<String>,
    pub inputs: Vec<InputPattern>,
    /// The directories the command writes, which a build tree keeps between tickets.
    pub outputs: Vec<String>,
    /// A product with only path inputs that still writes compiled build outputs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub compiles: bool,
    /// The build command rereads the file `IGNITE_CORES_FILE` names while it runs and starts
    /// more threads as its grant grows, as `grows` on a family.
    #[serde(default)]
    pub grows: bool,
    /// Workspace packages a build of the whole workspace leaves out: with no packages named,
    /// `{packages}` stands for `--workspace --exclude <package>` for each. Products and families
    /// that select the same set of packages build with the same Cargo features, so they reuse
    /// each other's compiled crates instead of rebuilding them.
    #[serde(default)]
    pub exclude: Vec<String>,
}

impl Product {
    pub fn uses_build_slot(&self) -> bool {
        !self.outputs.is_empty()
            && (self.compiles
                || self.inputs.iter().any(|input| {
                    matches!(
                        input,
                        InputPattern::Crate(_)
                            | InputPattern::CrateLib(_)
                            | InputPattern::CrateClosure
                    )
                }))
    }
}

/// An `[[rebuild]]` entry of `ignite.toml`: an edit whose rebuild cost is measured.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RebuildEdit {
    pub name: String,
    /// What the edit does, in words, for people reading the counts.
    pub edit: String,
    /// The file the edit changes, relative to the checkout's root.
    pub file: String,
    /// The text the edit appends to `file`, such as a no-op item. The edit is undone by writing
    /// the file's old contents back.
    pub append: String,
    /// The build products whose rebuild is counted.
    pub products: Vec<String>,
}

/// A family with the group (file stem) that declared it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeclaredFamily {
    pub group: String,
    pub family: Family,
}

/// Every family and product from the manifest directory.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    pub families: BTreeMap<String, DeclaredFamily>,
    pub products: BTreeMap<String, Product>,
    /// Each family's `covered_by`, if set. Tip verification runs the covering family's checks,
    /// which detect every fault the covered family's checks detect.
    pub covered_by: BTreeMap<String, String>,
}

/// A manifest that cannot be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestError {
    pub file: PathBuf,
    pub key: String,
    pub message: String,
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.key.is_empty() {
            write!(f, "{}: {}", self.file.display(), self.message)
        } else {
            write!(f, "{}: {}: {}", self.file.display(), self.key, self.message)
        }
    }
}

impl std::error::Error for ManifestError {}

/// The `covered_by` field of each family table, read in a second pass over the same text.
#[derive(Deserialize)]
struct CoverFile {
    #[serde(default)]
    family: BTreeMap<String, CoverTable>,
}

#[derive(Deserialize)]
struct CoverTable {
    covered_by: Option<String>,
}

/// The field name of [`Manifest::covered_by`] in a family table.
const COVERED_BY: &str = "covered_by";

#[derive(Deserialize)]
struct ManifestFile {
    #[serde(default)]
    family: BTreeMap<String, Family>,
    #[serde(default)]
    product: BTreeMap<String, Product>,
}

impl Manifest {
    /// Parses every manifest file, given as (path, text), and checks them against each other.
    pub fn from_files(files: &[(PathBuf, String)]) -> Result<Manifest, ManifestError> {
        Self::from_files_with_unknown(files).map(|(manifest, _)| manifest)
    }

    /// Parses like [`Manifest::from_files`] and also returns each key no family or product
    /// declares, as `file: key`, so that the caller can warn about it. As in `ignite.toml`,
    /// an unknown key is not an error, so that a key added to a manifest never stops a
    /// daemon built before it.
    pub fn from_files_with_unknown(
        files: &[(PathBuf, String)],
    ) -> Result<(Manifest, Vec<String>), ManifestError> {
        let mut unknown = Vec::new();
        let mut manifest = Manifest::default();
        let mut origin: BTreeMap<String, &Path> = BTreeMap::new();
        for (path, text) in files {
            let error = |key: String, message: String| ManifestError {
                file: path.clone(),
                key,
                message,
            };
            let (parsed, ignored): (ManifestFile, _) =
                crate::config::parse_lenient(text).map_err(|e| error(String::new(), e))?;
            unknown.extend(
                ignored
                    .into_iter()
                    .filter(|key| !is_cover_key(key))
                    .map(|key| format!("{}: {key}", path.display())),
            );
            let covers: CoverFile =
                toml::from_str(text).map_err(|e| error(String::new(), e.to_string()))?;
            for (name, table) in covers.family {
                if let Some(covering) = table.covered_by {
                    manifest.covered_by.insert(name, covering);
                }
            }
            let group = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_owned();
            for (name, family) in parsed.family {
                let key = format!("family.{name}");
                check_family(&family)
                    .map_err(|(field, message)| error(format!("{key}.{field}"), message))?;
                if let Some(first) = origin.insert(key.clone(), path) {
                    return Err(error(
                        key,
                        format!("already declared in {}", first.display()),
                    ));
                }
                manifest.families.insert(
                    name,
                    DeclaredFamily {
                        group: group.clone(),
                        family,
                    },
                );
            }
            for (name, product) in parsed.product {
                let key = format!("product.{name}");
                if product.build.trim().is_empty() {
                    return Err(error(
                        format!("{key}.build"),
                        "must not be empty".to_owned(),
                    ));
                }
                if product.outputs.is_empty() {
                    return Err(error(
                        format!("{key}.outputs"),
                        "names no directory".to_owned(),
                    ));
                }
                if let Some(first) = origin.insert(key.clone(), path) {
                    return Err(error(
                        key,
                        format!("already declared in {}", first.display()),
                    ));
                }
                manifest.products.insert(name, product);
            }
        }
        for (name, declared) in &manifest.families {
            let list_needs = declared.family.list_needs.iter().flatten();
            let named = declared
                .family
                .needs
                .iter()
                .map(|p| ("needs", p))
                .chain(list_needs.map(|p| ("list_needs", p)));
            for (index, (field, product)) in named.enumerate() {
                if !manifest.products.contains_key(product) {
                    return Err(ManifestError {
                        file: origin[&format!("family.{name}")].to_path_buf(),
                        key: format!("family.{name}.{field}[{index}]"),
                        message: format!("no product named {product:?} is declared"),
                    });
                }
            }
        }
        check_covers(&manifest).map_err(|(name, message)| ManifestError {
            file: origin[&format!("family.{name}")].to_path_buf(),
            key: format!("family.{name}.{COVERED_BY}"),
            message,
        })?;
        Ok((manifest, unknown))
    }
}

/// Whether `key`, a dotted path the family tables did not declare, is a family's `covered_by`,
/// which the second pass reads.
fn is_cover_key(key: &str) -> bool {
    key.strip_prefix("family.")
        .and_then(|rest| rest.rsplit_once('.'))
        .is_some_and(|(_, field)| field == COVERED_BY)
}

/// Every `covered_by` names a declared family, and no family covers itself, directly or
/// through a chain. Returns the family at fault and what is wrong.
fn check_covers(manifest: &Manifest) -> Result<(), (String, String)> {
    for (name, covering) in &manifest.covered_by {
        if !manifest.families.contains_key(covering) {
            return Err((
                name.clone(),
                format!("no family named {covering:?} is declared"),
            ));
        }
        let mut at = covering;
        for _ in 0..=manifest.covered_by.len() {
            if at == name {
                return Err((name.clone(), "the family covers itself".to_owned()));
            }
            match manifest.covered_by.get(at) {
                Some(next) => at = next,
                None => break,
            }
        }
    }
    Ok(())
}

/// [`check_family`] for `platforms` and `defer_platforms`.
fn check_platforms(family: &Family) -> Result<(), (String, String)> {
    let fail = |field: &str, message: &str| Err((field.to_owned(), message.to_owned()));
    match &family.platforms {
        Platforms::Each(list) if list.is_empty() => {
            return fail("platforms", "names no operating system");
        }
        Platforms::AnyOf(list) if list.len() < 2 => {
            return fail(
                "platforms",
                "any_of must name at least two operating systems",
            );
        }
        Platforms::AnyOf(list)
            if list
                .iter()
                .enumerate()
                .any(|(i, os)| list[..i].contains(os)) =>
        {
            return fail("platforms", "any_of names an operating system twice");
        }
        _ => {}
    }
    if !family.defer_platforms.is_empty()
        && !matches!(&family.platforms, Platforms::Each(platforms) | Platforms::AnyOf(platforms)
            if family.defer_platforms.iter().all(|os| platforms.contains(os)))
    {
        return fail("defer_platforms", "must be a subset of the named platforms");
    }
    Ok(())
}

/// The field at fault, after `family.<name>.`, and what is wrong with it.
fn check_family(family: &Family) -> Result<(), (String, String)> {
    let fail = |field: &str, message: &str| Err((field.to_owned(), message.to_owned()));
    if family.machine_relative
        && (family.adapter != Adapter::Jsonl
            || family.kind != Kind::Regression
            || family.platforms.is_any())
    {
        return fail(
            "machine_relative",
            "requires a JSONL regression family with named platforms",
        );
    }
    check_platforms(family)?;
    if family.tip_claim_seconds == Some(0) {
        return fail("tip_claim_seconds", "must be above zero");
    }
    if family.listing_uses_compile_inputs && family.adapter != Adapter::Nextest {
        return fail(
            "listing_uses_compile_inputs",
            "requires adapter = \"nextest\"",
        );
    }
    if family.inputs.is_empty() {
        return fail("inputs", "must name what the checks read");
    }
    for (package, patterns) in &family.package_inputs {
        let field = format!("package_inputs.{package}");
        if patterns.is_empty() {
            return fail(&field, "must name what the package's checks read");
        }
        // `crate-closure` already starts from the package that holds each check, so it belongs
        // in `inputs`, where it covers every package.
        if patterns.contains(&InputPattern::CrateClosure) {
            return fail(&field, "crate-closure belongs in the family's inputs");
        }
    }
    if family.digest_inputs.contains(&InputPattern::CrateClosure) {
        return fail(
            "digest_inputs",
            "crate-closure belongs in the family's inputs",
        );
    }
    if !family.check_inputs.is_empty() {
        if family.adapter != Adapter::Jsonl {
            return fail("check_inputs", "requires adapter = \"jsonl\"");
        }
        let not_paths = family
            .check_inputs
            .iter()
            .any(|text| !matches!(InputPattern::from(text.clone()), InputPattern::Path(_)));
        if not_paths {
            return fail("check_inputs", "names paths, not crates");
        }
    }
    if family.digest_changes_run_in_gate {
        if family.adapter != Adapter::Jsonl {
            return fail("digest_changes_run_in_gate", "requires adapter = \"jsonl\"");
        }
        if family.digest_inputs.is_empty() {
            return fail(
                "digest_changes_run_in_gate",
                "requires digest_inputs to name the files that determine check digests",
            );
        }
    }
    if !family.digest_gate_inputs.is_empty() && !family.digest_changes_run_in_gate {
        return fail(
            "digest_gate_inputs",
            "requires digest_changes_run_in_gate = true",
        );
    }
    for (check, paths) in &family.digest_gate_inputs {
        if check.is_empty() || paths.is_empty() {
            return fail(
                "digest_gate_inputs",
                "requires a check glob and at least one path",
            );
        }
    }
    match (family.kind, &family.next) {
        (Kind::Exploration, None) => {
            return fail("next", "is required for an exploration family");
        }
        (Kind::Regression, Some(_)) => {
            return fail("next", "is only for an exploration family");
        }
        _ => {}
    }
    if family.adapter == Adapter::Jsonl {
        if family.list.is_none() {
            return fail("list", "is required for the jsonl adapter");
        }
        if family.run.is_none() {
            return fail("run", "is required for the jsonl adapter");
        }
    }
    Ok(())
}

mod system_ties;

#[cfg(test)]
mod tests;
