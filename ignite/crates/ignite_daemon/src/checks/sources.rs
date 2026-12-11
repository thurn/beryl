//! What the check runner reads besides the traits in [`crate::server::Context`]: facts about a
//! build tree ([`TreeSource`]) and each check's record at the hub ([`CheckHistory`]), with their
//! real implementations.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use std::collections::{BTreeMap, HashMap};

use ignite_core::config::Os;
use ignite_core::ids::{Commit, TreeId};
use ignite_core::inputs::CrateGraph;
use ignite_core::protocol::hub::{
    CHECK_STATS_PAGE_SIZE, CheckFix, CheckStatsPage, CheckStatsReply, MAX_BODY_BYTES,
};
use ignite_core::score::{self, ProductCatch};
use ignite_core::traits::{Error, Result};
use ignite_git::changed::{self, WorktreeChanges};

use crate::build::{DirectoryTrees, TreeFacts};

/// How long a request for a family's record may take before it counts as unreachable. This is
/// the hub client's own limit.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// What the check runner needs to know about build trees.
pub trait TreeSource: Send + Sync {
    /// The tree whose working directory holds `cwd`, if any does.
    fn tree_of(&self, cwd: &Path) -> Option<TreeId>;
    /// The tree's working directory.
    fn path(&self, tree: &TreeId) -> Option<PathBuf>;
    /// Every file git tracks in the tree, relative to it with `/` separators.
    fn tracked(&self, path: &Path) -> Result<Vec<String>>;
    /// The workspace packages of every Cargo workspace in the tree.
    fn crate_graph(&self, path: &Path, tracked: &[String]) -> Result<CrateGraph>;
    /// The commit the tree's branch is at.
    fn head(&self, path: &Path) -> Result<Commit>;
    /// The paths the tree changes since its branch left `base` (such as `origin/staging`),
    /// uncommitted edits and new files included.
    fn changes(&self, path: &Path, base: &str) -> Result<WorktreeChanges>;
}

impl TreeSource for DirectoryTrees {
    fn tree_of(&self, cwd: &Path) -> Option<TreeId> {
        crate::trees::root::tree_at(
            &self
                .db
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            cwd,
        )
    }

    fn path(&self, tree: &TreeId) -> Option<PathBuf> {
        TreeFacts::path(self, tree)
    }

    fn tracked(&self, path: &Path) -> Result<Vec<String>> {
        TreeFacts::tracked(self, path)
    }

    fn crate_graph(&self, path: &Path, tracked: &[String]) -> Result<CrateGraph> {
        TreeFacts::crate_graph(self, path, tracked)
    }

    fn head(&self, path: &Path) -> Result<Commit> {
        ignite_git::refs::head(path)
    }

    fn changes(&self, path: &Path, base: &str) -> Result<WorktreeChanges> {
        changed::worktree(path, base)
    }
}

/// Each check's runs, failures and costs, as the hub keeps them.
pub trait CheckHistory: Send + Sync {
    /// `GET /checks/stats?family=`.
    fn stats(&self, family: &str) -> Result<CheckStatsReply>;

    /// `GET /checks/fix-outcomes?check=`.
    fn fix_outcomes(&self, check: &str) -> Result<Vec<CheckFix>>;

    /// `GET /checks/fix-outcomes?outcome=product`.
    fn product_fixes(&self) -> Result<Vec<CheckFix>>;

    /// [`CheckHistory::stats`] with each check's runs and failures in `areas` only, or in every
    /// area when `areas` is empty. The family's failure rate still counts every area. The gate
    /// scores a check by the areas its change touches, and the `rust` family's record in every
    /// area was 10 MB, which took the hub 14 s to send.
    fn stats_in(&self, family: &str, areas: &[String]) -> Result<CheckStatsReply> {
        let mut reply = self.stats(family)?;
        if !areas.is_empty() {
            for check in &mut reply.checks {
                check.areas.retain(|a| areas.contains(&a.area));
            }
        }
        Ok(reply)
    }

    /// [`CheckHistory::stats_in`] as the record stood at the start of `day` (days since the Unix
    /// epoch), which tip verification scores from so that a round's own results do not reorder
    /// the next round's selection the same day. Each check's `last_result` is its newest result
    /// on `platform` (`None` for a portable check), read as it is now. A history that keeps no
    /// such record answers with the current one and no newest results.
    fn stats_in_day(
        &self,
        family: &str,
        areas: &[String],
        day: i64,
        platform: Option<Os>,
    ) -> Result<CheckStatsReply> {
        let _ = (day, platform);
        self.stats_in(family, areas)
    }
}

/// How tip verification reads the hub's records (see [`CheckHistory::stats_in_day`]).
#[derive(Clone, Copy, Debug)]
pub(crate) struct TipView<'a> {
    /// Days since the Unix epoch: the records as they stood at the start of that day.
    pub day: i64,
    /// The platform of each family's checks in the round, whose newest results the hub adds.
    /// A family that is not here is read as portable.
    pub platforms: &'a HashMap<String, Option<Os>>,
}

/// Reads check records as [`stats_of`] does, and uses only product catches in their failure
/// counts.
pub(super) fn scoring_stats<'a>(
    checks: &super::Checks,
    families: impl Iterator<Item = &'a str>,
    areas: &[String],
    catches: &[ProductCatch],
    tip: Option<TipView<'_>>,
) -> BTreeMap<String, CheckStatsReply> {
    let mut stats = stats_of(checks.history.as_ref(), families, areas, tip);
    for reply in stats.values_mut() {
        score::use_product_catches(reply, catches, areas);
    }
    stats
}

/// Each family's record at the hub with the runs and failures in `areas` only (see
/// [`CheckHistory::stats_in`]), all asked at once. A family the hub gave no record for is
/// left out. Asked one after another, the 30 families of one gate took 85 s.
/// With `tip`, each record is as tip verification reads it ([`CheckHistory::stats_in_day`]).
pub(crate) fn stats_of<'a>(
    history: &dyn CheckHistory,
    families: impl Iterator<Item = &'a str>,
    areas: &[String],
    tip: Option<TipView<'_>>,
) -> BTreeMap<String, CheckStatsReply> {
    let families: std::collections::BTreeSet<&str> = families.collect();
    std::thread::scope(|scope| {
        let asked: Vec<_> = families
            .into_iter()
            .map(|family| {
                scope.spawn(move || {
                    let reply = match tip {
                        Some(tip) => history.stats_in_day(
                            family,
                            areas,
                            tip.day,
                            tip.platforms.get(family).copied().flatten(),
                        ),
                        None => history.stats_in(family, areas),
                    };
                    (family, reply)
                })
            })
            .collect();
        asked
            .into_iter()
            .filter_map(|thread| {
                let (family, reply) = thread.join().ok()?;
                match reply {
                    Ok(reply) => Some((family.to_owned(), reply)),
                    Err(error) => {
                        eprintln!("ignite: no check history for {family}: {error}");
                        None
                    }
                }
            })
            .collect()
    })
}

impl super::Checks {
    /// The fixes the hub recorded for `check` in the last 30 days, regression fixes with the
    /// first bad commit and the commit that fixed it (see [`CheckHistory::fix_outcomes`]).
    pub(crate) fn fix_outcomes(&self, check: &str) -> Result<Vec<CheckFix>> {
        self.history.fix_outcomes(check)
    }
}

/// The hub's record of checks, read over HTTP.
#[derive(Clone, Debug)]
pub struct HubHistory {
    /// `<url>/<project>/api`.
    pub base: String,
    pub token: String,
}

/// `text` percent-encoded for a query parameter.
pub(crate) fn encoded(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

impl CheckHistory for HubHistory {
    fn stats(&self, family: &str) -> Result<CheckStatsReply> {
        self.stats_in(family, &[])
    }

    fn stats_in(&self, family: &str, areas: &[String]) -> Result<CheckStatsReply> {
        read_stats(family, areas, None, |path| {
            self.get(&format!("{}{path}", self.base))
        })
    }

    fn stats_in_day(
        &self,
        family: &str,
        areas: &[String],
        day: i64,
        platform: Option<Os>,
    ) -> Result<CheckStatsReply> {
        read_stats(family, areas, Some((day, platform)), |path| {
            self.get(&format!("{}{path}", self.base))
        })
    }

    fn fix_outcomes(&self, check: &str) -> Result<Vec<CheckFix>> {
        self.get(&format!(
            "{}/checks/fix-outcomes?check={}",
            self.base,
            encoded(check)
        ))
    }

    fn product_fixes(&self) -> Result<Vec<CheckFix>> {
        self.get(&format!(
            "{}/checks/fix-outcomes?outcome=product",
            self.base
        ))
    }
}

/// Reads all pages with the requested areas and keeps the summary from the first page. With
/// `tip`, the records are as they stood at the start of its day, with each check's newest
/// result on its platform (see [`CheckHistory::stats_in_day`]).
pub(crate) fn read_stats(
    family: &str,
    areas: &[String],
    tip: Option<(i64, Option<Os>)>,
    get: impl Fn(&str) -> Result<CheckStatsPage>,
) -> Result<CheckStatsReply> {
    let mut path = format!(
        "/checks/stats?family={}&limit={CHECK_STATS_PAGE_SIZE}",
        encoded(family)
    );
    for area in areas {
        path.push_str("&area=");
        path.push_str(&encoded(area));
    }
    if let Some((day, platform)) = tip {
        path.push_str("&day=");
        path.push_str(&day.to_string());
        path.push_str("&platform=");
        path.push_str(platform.map_or("", Os::as_str));
    }

    let first = get(&path)?;
    let mut reply = first.reply;
    let mut next = first.next_after;
    while let Some(after) = next {
        if reply.checks.last().is_none_or(|row| row.check != after) {
            return Err(Error::Invalid(format!(
                "invalid history cursor for {family}"
            )));
        }
        let page = get(&format!("{path}&after={}", encoded(after.as_str())))?;
        if page.reply.family != family
            || page
                .reply
                .checks
                .first()
                .is_some_and(|row| row.check <= after)
            || page
                .next_after
                .as_ref()
                .is_some_and(|cursor| *cursor <= after)
        {
            return Err(Error::Invalid(format!(
                "invalid history page after {after}"
            )));
        }
        reply.checks.extend(page.reply.checks);
        next = page.next_after;
    }
    Ok(reply)
}

impl HubHistory {
    fn get<T: serde::de::DeserializeOwned>(&self, url: &str) -> Result<T> {
        // Share connections across pages and keep the timeout per request.
        static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
            ureq::Agent::new_with_config(
                ureq::Agent::config_builder()
                    .timeout_global(Some(REQUEST_TIMEOUT))
                    .build(),
            )
        });
        let mut response = AGENT
            .get(url)
            .header("Authorization", &format!("Bearer {}", self.token))
            .call()
            .map_err(|e| Error::Unreachable(e.to_string()))?;
        // An older hub may still send a whole family's history in one reply.
        let bytes = response
            .body_mut()
            .with_config()
            .limit(MAX_BODY_BYTES)
            .read_to_vec()
            .map_err(|e| Error::Unreachable(e.to_string()))?;
        serde_json::from_slice(&bytes).map_err(|e| Error::Invalid(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use ignite_core::protocol::hub::{AreaStats, CheckState, CheckStats};

    use super::*;
    use crate::hubclient::tests::FakeHttpHub;

    #[test]
    fn scoring_reads_the_history_of_a_large_family() {
        let counts = (0..8)
            .map(|i| AreaStats {
                area: format!("package_{i}"),
                runs: 20,
                failures: 1,
            })
            .collect::<Vec<_>>();
        let reply = CheckStatsReply {
            family: "replay".to_owned(),
            family_rate: 0.05,
            runs: Some(4_800_000),
            checks: (0..30_000)
                .map(|i| CheckStats {
                    last_result: None,
                    check: format!("replay:scenario-{i}/answer/you/852x393@3")
                        .parse()
                        .unwrap(),
                    family: "replay".to_owned(),
                    state: CheckState::On,
                    areas: counts.clone(),
                    median_cost: Some(1.0),
                    unit: "instructions".to_owned(),
                })
                .collect(),
            startup_billions: None,
            startup_cpu_s: None,
        };
        let body = serde_json::to_string(&reply).unwrap();
        assert!(body.len() > 10 * 1024 * 1024);
        let hub = FakeHttpHub::start(move |_, _, _| (200, body.clone()));
        let history = HubHistory {
            base: format!("http://127.0.0.1:{}/test/api", hub.port),
            token: "secret".to_owned(),
        };
        let areas = counts
            .into_iter()
            .map(|count| count.area)
            .collect::<Vec<_>>();
        let scored = stats_of(&history, ["replay"].into_iter(), &areas, None);
        assert_eq!(scored.get("replay"), Some(&reply));
    }
}
