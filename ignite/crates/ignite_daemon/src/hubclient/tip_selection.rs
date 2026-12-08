//! Reads the frozen partitions of a shared tip selection.

use std::collections::BTreeMap;

use ignite_core::config::Os;
use ignite_core::ids::Commit;
use ignite_core::protocol::hub::{CHECK_PAGE_BYTES, MAX_BODY_BYTES, ResultKey};
use ignite_core::tipround::{
    PortableTipBudget, TIP_SELECTION_PAGE_SIZE, TipSelection, TipSelectionSummary,
};
use ignite_core::traits::{Error, Result};

use super::HubClient;

impl HubClient {
    pub(super) fn read_tip_selection(&self, commit: &Commit) -> Result<Option<TipSelection>> {
        match self.read_paged_selection(commit) {
            // A missing route means an older hub. Restart the read using its full reply.
            Err(Error::NotFound(_)) => match self.get_with_limit(
                "/tips/selection",
                &[("commit", commit.to_string())],
                Some(MAX_BODY_BYTES),
            ) {
                Err(Error::NotFound(_)) => Ok(None),
                reply => reply,
            },
            reply => reply,
        }
    }

    fn read_paged_selection(&self, commit: &Commit) -> Result<Option<TipSelection>> {
        let summary: Option<TipSelectionSummary> =
            self.get("/tips/selection/summary", &[("commit", commit.to_string())])?;
        let Some(summary) = summary else {
            return Ok(None);
        };
        let portable = PortableTipBudget {
            after: self.selection_partition(
                commit,
                &summary.snapshot,
                None,
                summary.portable_keys,
            )?,
            billions: summary.portable_billions,
        };
        let mut native = BTreeMap::new();
        for (platform, count) in summary.native_keys {
            let after =
                self.selection_partition(commit, &summary.snapshot, Some(platform), count)?;
            native.insert(platform, after);
        }
        Ok(Some(TipSelection {
            commit: commit.clone(),
            portable,
            native,
        }))
    }

    fn selection_partition(
        &self,
        commit: &Commit,
        snapshot: &str,
        platform: Option<Os>,
        count: usize,
    ) -> Result<Vec<ResultKey>> {
        let partition = platform.map_or("portable", Os::as_str);
        let mut query = [
            ("commit", commit.to_string()),
            ("snapshot", snapshot.to_owned()),
            ("partition", partition.to_owned()),
            ("offset", String::new()),
        ];
        let mut keys = Vec::new();
        while keys.len() < count {
            query[3].1 = keys.len().to_string();
            let page: Vec<ResultKey> = self.get_with_limit(
                "/tips/selection/page",
                &query,
                Some(CHECK_PAGE_BYTES as u64),
            )?;
            if page.is_empty()
                || page.len() > (count - keys.len()).min(TIP_SELECTION_PAGE_SIZE)
                || page.iter().any(|key| key.platform != platform)
            {
                return Err(Error::Invalid(format!(
                    "invalid {partition} tip selection page at offset {} for {commit}",
                    keys.len()
                )));
            }
            keys.extend(page);
        }
        Ok(keys)
    }
}
