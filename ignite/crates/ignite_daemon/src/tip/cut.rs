//! Cutting a round's checks into the numbered batches every machine claims alike (see
//! `families`).

use std::collections::{BTreeMap, BTreeSet, HashSet};

use ignite_core::ids::{CheckName, Commit};
use ignite_core::tipround::{self, TipCosts, TipCostsRequest};

use super::families::FamilyBatches;
use super::{Listed, TipCheck};
use crate::server::Context;

/// The batches grouped by family, keeping their order.
pub(super) fn by_family(batches: Vec<(String, u32, Vec<CheckName>)>) -> Vec<FamilyBatches> {
    let mut families: Vec<FamilyBatches> = Vec::new();
    for (family, batch, names) in batches {
        match families.last_mut() {
            Some((previous, numbered)) if *previous == family => numbered.push((batch, names)),
            _ => families.push((family, vec![(batch, names)])),
        }
    }
    families
}

/// The costs a round at `tip` cuts `family` by, as the hub fixed them for the tip. The claim
/// asked for is the family's own `tip_claim_seconds` (`claim`) when it declares one, else
/// `tip.claim_seconds`. A hub that cannot answer leaves the family cut as one nobody has
/// measured, which every machine in the same position cuts alike.
pub(super) fn family_costs(
    ctx: &Context,
    tip: &Commit,
    family: &str,
    claim: Option<f64>,
) -> TipCosts {
    let claim_seconds = claim.unwrap_or(ctx.config.tip.claim_seconds);
    let request = TipCostsRequest {
        commit: tip.clone(),
        family: family.to_owned(),
        claim_seconds,
    };
    ctx.hub.tip_costs(&request).unwrap_or_else(|error| {
        eprintln!("ignite: tip verification: no costs for {family}, cutting by count: {error}");
        TipCosts::unmeasured(claim_seconds)
    })
}

/// The checks to run, in claimable batches. Each family that has a check to run is cut from
/// all its checks in `listed`, sorted by name, with the costs `costs` gives for it, so every
/// machine cuts the same batches; each batch keeps only the checks in `to_run`, and a batch
/// left empty is dropped with its number. Families in `single_batch` keep all of their checks
/// in batch `0` without cutting by cost. Families with checks only this machine's platform
/// can run come first.
pub(super) fn batches(
    listed: &[Listed],
    to_run: &[&TipCheck],
    costs: &dyn Fn(&str) -> TipCosts,
    single_batch: &BTreeSet<String>,
) -> Vec<(String, u32, Vec<CheckName>)> {
    let wanted: HashSet<&CheckName> = to_run.iter().map(|c| &c.check).collect();
    let working: HashSet<&str> = to_run.iter().map(|c| c.family.as_str()).collect();
    let mut families: BTreeMap<(bool, &str), Vec<CheckName>> = BTreeMap::new();
    for check in listed {
        if !working.contains(check.family.as_str()) {
            continue;
        }
        families
            .entry((check.portable, check.family.as_str()))
            .or_default()
            .push(check.check.clone());
    }
    let mut batches = Vec::new();
    for ((_, family), mut names) in families {
        names.sort();
        names.dedup();
        if single_batch.contains(family) {
            let run: Vec<CheckName> = names.into_iter().filter(|n| wanted.contains(n)).collect();
            if !run.is_empty() {
                batches.push((family.to_owned(), 0, run));
            }
            continue;
        }
        let family_costs = costs(family);
        for (index, cut) in tipround::cut(&names, &family_costs).into_iter().enumerate() {
            let batch = u32::try_from(index).unwrap_or(u32::MAX);
            let run: Vec<CheckName> = cut.into_iter().filter(|n| wanted.contains(n)).collect();
            if !run.is_empty() {
                batches.push((family.to_owned(), batch, run));
            }
        }
    }
    batches
}

#[cfg(test)]
mod tests {
    use ignite_core::ids::{CheckName, InputHash};
    use ignite_core::protocol::hub::ResultKey;
    use ignite_core::tipround::TipCosts;

    use super::*;
    use crate::tip::TipCheckKind;

    fn tip_check(name: &str) -> TipCheck {
        let check = CheckName::new(name).unwrap();
        let family = check.family().to_owned();
        let key = ResultKey {
            check: check.clone(),
            hash: InputHash::new("a".repeat(64)).unwrap(),
            platform: None,
        };
        TipCheck {
            check,
            family,
            key,
            inputs: Vec::new().into(),
            runnable: true,
            reuse: true,
            machine_relative: false,
            kind: TipCheckKind::Build,
        }
    }

    #[test]
    fn single_batch_keeps_all_family_checks_in_batch_zero_regardless_of_cost() {
        let checks: Vec<TipCheck> = ["lint:a", "lint:b", "lint:c", "lint:d"]
            .into_iter()
            .map(tip_check)
            .collect();
        let listed: Vec<Listed> = checks
            .iter()
            .map(|c| Listed {
                check: c.check.clone(),
                family: c.family.clone(),
                portable: true,
            })
            .collect();
        let to_run: Vec<&TipCheck> = checks.iter().collect();
        let high_costs = |_: &str| TipCosts {
            claim_seconds: 60.0,
            costs: checks.iter().map(|c| (c.check.to_string(), 60.0)).collect(),
        };

        let split = batches(&listed, &to_run, &high_costs, &BTreeSet::new());
        assert_eq!(split.len(), 4);

        let single = BTreeSet::from(["lint".to_owned()]);
        let merged = batches(&listed, &to_run, &high_costs, &single);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].0, "lint");
        assert_eq!(merged[0].1, 0);
        assert_eq!(merged[0].2.len(), 4);
    }
}
