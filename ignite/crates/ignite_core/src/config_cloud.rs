//! The tables of `ignite.toml` that say which machines may take a ticket beyond its check
//! families, and how workers run in a cloud provider's containers.
//!
//! ```toml
//! # Every capability a machine may offer and a ticket may need, each with a description.
//! [capabilities]
//! gpu = "a real GPU"
//! person = "offered by no machine"
//! # Not a capability: a ticket that changes Ignite's released source needs the one it names
//! # (see `crate::release_source`).
//! release-source = "gpu"
//!
//! # A ticket that changes a file matching a pattern needs the capability it maps to.
//! [capabilities.paths]
//! "tools/cloud/**" = "fleet"
//!
//! # A fleet machine offers every capability except those it lacks.
//! [machine.slow]
//! lacks = ["gpu"]
//!
//! # The cloud: one pseudo-machine whose sessions a fleet machine launches.
//! [pool.cloud]
//! launcher = "slow"
//! environment = "env_..."
//! repository = "https://example.com/repository"
//! # The families a container cannot run, each with the reason. It runs every other family
//! # whose platforms include Linux.
//! skips = { native = "needs a macOS host" }
//! # Paths whose change the cloud may not land, because the families that check them are skipped.
//! refuse_paths = ["app/**"]
//! offers = []
//! cores = 4
//! launch_tier = "haiku"
//! listener = "https://hub.example:8444"
//!
//! # Optional: lets the operator's manual launch start a native Codex Cloud thread instead.
//! [pool.cloud.codex]
//! environment = "asenvcfg_..."
//! program = "ignite-codex-cloud"
//! client = "0.173.0"
//! worker_env = "/workspace/tools/env.sh"
//!
//! # A command a session may have a fleet machine run (see `config_delegate.rs`).
//! [pool.cloud.delegates.video]
//! capability = "gpu"
//! program = ["just", "video"]
//! root_default = "recordings"
//! verbs = { find = [] }
//! ```

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// `[capabilities]`: the capability names with a one-line description each, and in `paths` the
/// file patterns whose change makes a ticket need one. Ignite's code names no capability.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    /// Path patterns, as in a family's `inputs`, each mapped to the capability a ticket that
    /// changes a matching file needs.
    #[serde(default)]
    pub paths: BTreeMap<String, String>,
    /// The capability a ticket needs when it changes a file of Ignite's released source, the
    /// files a landing moves the release ref for ([`crate::release_source::ignite_change`]).
    /// A key of its own rather than a path pattern, so that dispatch and the landing ask the
    /// same function. Spelled with a hyphen so that a daemon too old to know it reads it as one
    /// more capability name, which no ticket needs, instead of refusing the file.
    #[serde(
        default,
        rename = "release-source",
        skip_serializing_if = "Option::is_none"
    )]
    pub release_source: Option<String>,
    /// Each capability's name and description.
    #[serde(flatten)]
    pub names: BTreeMap<String, String>,
}

impl Capabilities {
    /// Whether `name` is a declared capability.
    pub fn declares(&self, name: &str) -> bool {
        self.names.contains_key(name)
    }

    /// Each capability that changing `files` makes a ticket need, with the pattern and the
    /// first file that matched it. A capability two patterns map to appears once, from the
    /// first pattern in order. `release-source` comes first, reported with that key as its
    /// pattern.
    pub fn derived_from<'a>(&'a self, files: &'a [String]) -> Vec<(&'a str, &'a str, &'a str)> {
        let mut found = Vec::new();
        let mut seen = BTreeSet::new();
        if let Some(capability) = &self.release_source {
            let at = crate::release_source::Source::ignite("");
            if let Some(file) = files
                .iter()
                .find(|file| crate::release_source::ignite_change(at, file))
            {
                seen.insert(capability.as_str());
                found.push((capability.as_str(), RELEASE_SOURCE_KEY, file.as_str()));
            }
        }
        for (pattern, capability) in &self.paths {
            if seen.contains(capability.as_str()) {
                continue;
            }
            if let Some(file) = files
                .iter()
                .find(|file| crate::inputs::path_matches(pattern, file))
            {
                seen.insert(capability.as_str());
                found.push((capability.as_str(), pattern.as_str(), file.as_str()));
            }
        }
        found
    }
}

/// The key of [`Capabilities::release_source`], which a need it derives names as its pattern.
pub const RELEASE_SOURCE_KEY: &str = "release-source";

/// `[pool.cloud]`: workers in a cloud provider's containers, which dispatch treats as one
/// pseudo-machine running Linux.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudPool {
    /// The fleet machine whose daemon launches cloud sessions and asks for their work.
    pub launcher: String,
    /// The cloud environment the sessions start in.
    pub environment: String,
    /// The repository address the sessions clone.
    pub repository: String,
    /// The check families a container cannot run, each with the reason. A container runs
    /// every other family whose platforms include Linux (see [`CloudPool::families`]), so a
    /// family added later runs in the cloud unless someone says here why it cannot.
    #[serde(default)]
    pub skips: BTreeMap<String, String>,
    /// Path patterns, as in a family's `inputs`, whose change the cloud may not land: dispatch
    /// offers the cloud no ticket that names a matching file, and a session's `check` and
    /// `land` refuse a tree whose change touches one (see [`CloudPool::refused`]). They are the
    /// paths whose changes the families in `skips` exist to check, so a landing of them in the
    /// cloud would reach staging without one run of those families.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refuse_paths: Vec<String>,
    /// The capabilities the cloud offers, exactly; a capability added to `[capabilities]`
    /// later is not offered until it is added here.
    #[serde(default)]
    pub offers: Vec<String>,
    /// The cores a container has, for dispatch's `cores` check.
    #[serde(default = "default_cloud_cores")]
    pub cores: u32,
    /// The tree ceiling of a container's one tree, in GB. A fleet machine hears its ceiling
    /// from the hub, but a container hears no fleet notice, so without this it uses the
    /// fleet default, whose half (the free space a build waits for) can be more than a
    /// container's disk has beside its tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree_ceiling_gb: Option<u32>,
    /// Path patterns, as in a family's `inputs`. Before a build that compiles, a session's tree
    /// takes a newer build pack from `[hub.mirror]` only when a file that one of them names
    /// changed between the pack it holds and the newer one, since the download costs a minute
    /// and a change elsewhere costs the build little. None takes a newer pack after any change.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repack_paths: Vec<String>,
    /// Compiler output directories that may be discarded to admit a specific product if
    /// the idle tree still lacks room after trimming replaced files and incremental caches.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reclaim: BTreeMap<String, Vec<String>>,
    /// Rebuildable outputs under the cloud worker's private home that may be reclaimed under
    /// disk pressure. Keys are the folder names in the cloud build pack.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub outside_reclaim: BTreeMap<String, OutsideCache>,
    /// The model tier of the short turn that starts a session.
    pub launch_tier: String,
    /// The program the launcher runs to start sessions and send them messages.
    #[serde(default = "default_cloud_program")]
    pub program: String,
    /// The public address of the hub's cloud listener (`IGNITE_HUB_CLOUD_LISTEN` behind its
    /// Funnel port), which each session's first prompt names. Without it the hub starts no
    /// cloud session, since a session could not reach it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listener: Option<String>,
    /// `[pool.cloud.delegates.<name>]`: commands a session may have a fleet machine run for it
    /// (see [`super::Delegate`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub delegates: BTreeMap<String, super::Delegate>,
    /// `[pool.cloud.codex]`: the native Codex Cloud driver, which only the operator's manual
    /// launch uses. Without it, a manual launch for Codex is refused as unavailable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex: Option<CodexDriver>,
}

/// An output outside the checkout that a cloud check can restore or rebuild on demand.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutsideCache {
    pub family: String,
    pub home: String,
    /// The tool's own exclusive lock, relative to its home, also held for manual runs.
    pub lock: String,
}

/// The version of the native Codex Cloud client whose primitives the adapter program wraps:
/// `prewarm_thread` with a saved environment, and `add_user_message` with a client message ID
/// (`codex-rs/cloud-client` at the tag `rust-v0.173.0`). An adapter built on any other version
/// is refused, because the admission and deduplication rules the launcher relies on are that
/// version's.
pub const CODEX_CLIENT_VERSION: &str = "0.173.0";

/// The version of the JSON protocol the launcher speaks to the adapter program on its standard
/// input and output.
pub const CODEX_PROTOCOL: u32 = 1;

/// `[pool.cloud.codex]`: how the launcher starts native Codex Cloud threads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodexDriver {
    /// The saved Cloud environment every thread is prewarmed in, which holds the repository
    /// checkout and the container setup.
    pub environment: String,
    /// The adapter program: a signed-in native Codex Cloud client that speaks
    /// [`CODEX_PROTOCOL`]. It holds its own credentials; the launcher passes it none.
    pub program: String,
    /// The native client version the adapter is built on, which must be
    /// [`CODEX_CLIENT_VERSION`].
    pub client: String,
    /// Environment script installed during container setup and sourced before worker commands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker_env: Option<String>,
    /// Project-specific preparation for a worker whose published environment is stale or whose
    /// managed checkout cannot be written. The launcher includes it in the first prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker_setup: Option<String>,
}

impl CodexDriver {
    /// Why this Ignite cannot drive the adapter, or `None` when it can.
    pub fn incompatibility(&self) -> Option<String> {
        (self.client != CODEX_CLIENT_VERSION).then(|| {
            format!(
                "[pool.cloud.codex] client is {}, but this Ignite drives only {CODEX_CLIENT_VERSION}",
                self.client
            )
        })
    }
}

impl CloudPool {
    /// The Codex driver, or why a Codex session cannot start: none is configured, or it names a
    /// client this Ignite cannot drive.
    pub fn codex_driver(&self) -> Result<&CodexDriver, String> {
        let driver = self
            .codex
            .as_ref()
            .ok_or_else(|| "[pool.cloud] has no codex driver".to_owned())?;
        match driver.incompatibility() {
            Some(reason) => Err(reason),
            None => Ok(driver),
        }
    }
}

impl CloudPool {
    /// The files of `files` that match a pattern of `refuse_paths`, in their order.
    pub fn refused<'a>(&self, files: &'a [String]) -> Vec<&'a str> {
        files
            .iter()
            .filter(|file| {
                self.refuse_paths
                    .iter()
                    .any(|pattern| crate::inputs::path_matches(pattern, file))
            })
            .map(String::as_str)
            .collect()
    }

    /// The families a container runs, by name, from `declared` (each family's name and
    /// platforms): those whose platforms include Linux, except the ones `skips` names.
    pub fn families<'a>(
        &self,
        declared: impl IntoIterator<Item = (&'a str, &'a crate::manifest::Platforms)>,
    ) -> Vec<String> {
        declared
            .into_iter()
            .filter(|(name, platforms)| {
                platforms.supports(super::Os::Linux) && !self.skips.contains_key(*name)
            })
            .map(|(name, _)| name.to_owned())
            .collect()
    }
}

fn default_cloud_cores() -> u32 {
    4
}

fn default_cloud_program() -> String {
    "claude".to_owned()
}

/// The prefix of the machine a cloud session works as, `cloud-<session>`.
pub const CLOUD_MACHINE_PREFIX: &str = "cloud-";

impl super::Config {
    /// The machine a cloud session works as when `hostname` is `cloud-<session>`: Linux,
    /// running the families of `manifest` that [`CloudPool::families`] gives. `None` for any
    /// other name, or with no `[pool.cloud]`.
    pub fn cloud_machine(
        &self,
        hostname: &str,
        manifest: &crate::manifest::Manifest,
    ) -> Option<super::Machine> {
        let cloud = self.pool.cloud.as_ref()?;
        let declared = manifest
            .families
            .iter()
            .map(|(name, declared)| (name.as_str(), &declared.family.platforms));
        hostname
            .starts_with(CLOUD_MACHINE_PREFIX)
            .then(|| super::Machine {
                os: Some(super::Os::Linux),
                families: Some(cloud.families(declared)),
                ..super::Machine::default()
            })
    }

    /// Each entry of `[pool.cloud] skips` that is wrong for `manifest`, with what is wrong:
    /// it names no family, its family does not run on Linux anyway, or its reason is empty.
    pub fn unjustified_cloud_skips(
        &self,
        manifest: &crate::manifest::Manifest,
    ) -> Vec<(String, &'static str)> {
        let Some(cloud) = &self.pool.cloud else {
            return Vec::new();
        };
        cloud
            .skips
            .iter()
            .filter_map(|(name, reason)| {
                let problem = match manifest.families.get(name) {
                    None => "names no family",
                    Some(declared) if !declared.family.platforms.supports(super::Os::Linux) => {
                        "names a family that does not run on Linux anyway"
                    }
                    Some(_) if reason.trim().is_empty() => "needs a reason",
                    Some(_) => return None,
                };
                Some((name.clone(), problem))
            })
            .collect()
    }

    /// Each pattern of `[pool.cloud] refuse_paths` that matches none of `tracked`, the files in
    /// the repository: a typo there would refuse nothing and let the changes it was meant to
    /// keep off the cloud land without their checks.
    pub fn unmatched_cloud_refusals<'a>(&'a self, tracked: &[String]) -> Vec<&'a str> {
        let Some(cloud) = &self.pool.cloud else {
            return Vec::new();
        };
        cloud
            .refuse_paths
            .iter()
            .filter(|pattern| {
                !tracked
                    .iter()
                    .any(|file| crate::inputs::path_matches(pattern, file))
            })
            .map(String::as_str)
            .collect()
    }

    /// The capabilities the fleet machine named `hostname` offers: every declared capability
    /// except those its `lacks` lists.
    pub fn machine_offers(&self, hostname: &str) -> BTreeSet<&str> {
        let lacks = self.machine(hostname).map(|m| m.lacks.as_slice());
        self.capabilities
            .names
            .keys()
            .map(String::as_str)
            .filter(|name| !lacks.is_some_and(|lacks| lacks.iter().any(|l| l == name)))
            .collect()
    }

    /// The capabilities the cloud offers: exactly `[pool.cloud] offers`, or none without a
    /// `[pool.cloud]` table.
    pub fn cloud_offers(&self) -> BTreeSet<&str> {
        self.pool
            .cloud
            .iter()
            .flat_map(|cloud| cloud.offers.iter().map(String::as_str))
            .collect()
    }

    /// `[capabilities]`, each machine's `lacks` and `[pool.cloud]`: every name refers to a
    /// declared capability or machine, and nothing is empty.
    pub(super) fn validate_capabilities(&self) -> Result<(), (String, String)> {
        let fail = |key: String, message: &str| Err((key, message.to_owned()));
        let capabilities = &self.capabilities;
        for (name, description) in &capabilities.names {
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            {
                return fail(
                    format!("capabilities.{name}"),
                    "capability names use lowercase ASCII letters, digits and hyphens",
                );
            }
            if description.trim().is_empty() {
                return fail(format!("capabilities.{name}"), "needs a description");
            }
        }
        let release = capabilities
            .release_source
            .iter()
            .map(|capability| (format!("capabilities.{RELEASE_SOURCE_KEY}"), capability));
        let paths = (capabilities.paths.iter())
            .map(|(pattern, capability)| (format!("capabilities.paths.\"{pattern}\""), capability));
        for (key, capability) in release.chain(paths) {
            if !capabilities.declares(capability) {
                return fail(key, "names an undeclared capability");
            }
        }
        for (name, machine) in &self.machine {
            if machine.lacks.iter().any(|c| !capabilities.declares(c)) {
                return fail(
                    format!("machine.{name}.lacks"),
                    "names an undeclared capability",
                );
            }
        }
        let Some(cloud) = &self.pool.cloud else {
            return Ok(());
        };
        for (key, value) in [
            ("launcher", &cloud.launcher),
            ("environment", &cloud.environment),
            ("repository", &cloud.repository),
            ("launch_tier", &cloud.launch_tier),
            ("program", &cloud.program),
        ] {
            if value.trim().is_empty() {
                return fail(format!("pool.cloud.{key}"), "must not be empty");
            }
        }
        if !self.machine.is_empty() && self.machine(&cloud.launcher).is_none() {
            return fail(
                "pool.cloud.launcher".to_owned(),
                "must name a machine in [machine]",
            );
        }
        if cloud.offers.iter().any(|c| !capabilities.declares(c)) {
            return fail(
                "pool.cloud.offers".to_owned(),
                "names an undeclared capability",
            );
        }
        if cloud.cores == 0 {
            return fail("pool.cloud.cores".to_owned(), "must be above zero");
        }
        if let Some(codex) = &cloud.codex {
            for (key, value) in [
                ("environment", &codex.environment),
                ("program", &codex.program),
                ("client", &codex.client),
            ] {
                if value.trim().is_empty() {
                    return fail(format!("pool.cloud.codex.{key}"), "must not be empty");
                }
            }
            if codex
                .worker_env
                .as_ref()
                .is_some_and(|path| !path.starts_with('/') || path.chars().any(char::is_control))
            {
                return fail(
                    "pool.cloud.codex.worker_env".to_owned(),
                    "must be an absolute Linux path on one line",
                );
            }
            if codex
                .worker_setup
                .as_ref()
                .is_some_and(|setup| setup.trim().is_empty() || codex.worker_env.is_none())
            {
                return fail(
                    "pool.cloud.codex.worker_setup".to_owned(),
                    "must give setup instructions and have a worker_env to check",
                );
            }
        }
        super::delegate::validate(&cloud.delegates, |c| capabilities.declares(c))
    }
}
