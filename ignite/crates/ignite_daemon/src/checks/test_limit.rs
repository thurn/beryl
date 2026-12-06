//! The `test_limit` of a family: the most of its checks one `ignite test` runs unless it is
//! given `--all` (see "Declaring a family" in `docs/ignite.md`).
//!
//! Matching is by substring, so `ignite test client-interface:`, `'client-interface:*'` or a
//! bare `client-interface` select every check of the family. In the week to 2026-12-06 such
//! runs of the 3D client's roughly 112,000 interface checks cost 3,000 to 34,000 CPU-seconds
//! each and were over half of what agents spent on that family on one machine, often to learn
//! what the landing gate, which runs the checks a change affects within its budget, would have
//! told them.

use ignite_core::protocol::client::{Exit, Reply};

use super::plan::thousands;
use super::verbs::render;
use super::{Checks, Prepared};

/// The refusal of a run whose names select more checks of some family than its `test_limit`,
/// or `None` when every family is within its limit or `all` asks for every selected check.
pub(super) fn refusal(checks: &Checks, prepared: &[Prepared], all: bool) -> Option<Reply> {
    if all {
        return None;
    }
    let lines: Vec<(String, String)> = prepared
        .iter()
        .filter_map(|p| {
            let (_, family) = checks.families().find(|(name, _)| *name == p.family)?;
            let selected: Vec<&str> = p.keyed.iter().map(|k| k.listed.check.as_str()).collect();
            over_limit(&p.family, family.test_limit?, &selected)
        })
        .flatten()
        .collect();
    (!lines.is_empty()).then(|| Reply::text(Exit::Usage, render(&lines)))
}

/// The lines that refuse `selected`, the checks of `family` some names matched, when there are
/// more than `limit` of them: how many, how to narrow the names, and how to run them all.
pub(crate) fn over_limit(
    family: &str,
    limit: usize,
    selected: &[&str],
) -> Option<Vec<(String, String)>> {
    if selected.len() <= limit {
        return None;
    }
    let example = selected.first().copied().unwrap_or(family);
    Some(vec![
        (
            "refused".to_owned(),
            format!(
                "these names select {} checks of {family}, over its test_limit of {}",
                thousands(selected.len()),
                thousands(limit),
            ),
        ),
        (
            "narrow".to_owned(),
            format!(
                "name fewer, by a longer part of a check's name such as `{example}`; \
                 `ignite check` runs the checks the change affects within the gate's budget"
            ),
        ),
        (
            "all".to_owned(),
            "`ignite test --all <names>` runs every check they select".to_owned(),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::over_limit;

    #[test]
    fn a_run_within_the_limit_is_not_refused() {
        let selected = [
            "client-interface:a/you/1024x640",
            "client-interface:a/opponent/1024x640",
        ];
        assert_eq!(over_limit("client-interface", 2, &selected), None);
    }

    #[test]
    fn a_run_over_the_limit_is_refused_with_how_to_narrow_and_run_all() {
        let names: Vec<String> = (0..2_001)
            .map(|i| format!("client-interface:recording-{i}/you/1440x900"))
            .collect();
        let selected: Vec<&str> = names.iter().map(String::as_str).collect();
        let lines = over_limit("client-interface", 2_000, &selected).expect("refused");
        let text: Vec<String> = lines.iter().map(|(l, v)| format!("{l} {v}")).collect();
        assert_eq!(
            text,
            [
                "refused these names select 2,001 checks of client-interface, over its \
                 test_limit of 2,000",
                "narrow name fewer, by a longer part of a check's name such as \
                 `client-interface:recording-0/you/1440x900`; `ignite check` runs the checks \
                 the change affects within the gate's budget",
                "all `ignite test --all <names>` runs every check they select",
            ]
        );
    }
}
