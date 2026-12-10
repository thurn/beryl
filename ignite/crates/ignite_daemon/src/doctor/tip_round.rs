//! The tip round's part of `ignite status`: the last round any machine recorded, and where the
//! green branch is.

use std::sync::Arc;

use ignite_core::ids::Commit;
use ignite_core::traits::Result;

use super::StatusSection;

/// Where the green branch is: its commit and how many commits the `staging` tip is ahead of it.
pub type GreenAt = Arc<dyn Fn() -> Result<(Commit, usize)> + Send + Sync>;

/// The last tip verification round any machine recorded at the hub: its tip, machine and where
/// its time went. With `repository.green` set, a second line says where `green` is.
pub struct TipRoundSection {
    pub hub: Arc<dyn ignite_core::traits::Hub>,
    pub clock: Arc<dyn ignite_core::traits::Clock>,
    /// `None` when `repository.green` is unset.
    pub green: Option<GreenAt>,
}

impl StatusSection for TipRoundSection {
    fn title(&self) -> &'static str {
        "tip round"
    }

    fn lines(&self) -> Vec<String> {
        let mut lines = vec![match self.hub.last_tip_round() {
            Ok(Some(round)) => {
                format!("{} on {}: {}", round.commit, round.machine, round.summary())
            }
            Ok(None) => "none recorded".to_owned(),
            Err(error) => format!("the hub did not answer: {error}"),
        }];
        match self.hub.tip_coverage() {
            Ok(coverage) => lines.extend(coverage.warnings(self.clock.now())),
            Err(error) => lines.push(format!("platform coverage: {error}")),
        }
        if let Some(green) = &self.green {
            lines.push(green_line(green()));
        }
        lines
    }
}

/// `ignite status`'s line for the green branch.
fn green_line(at: Result<(Commit, usize)>) -> String {
    match at {
        Ok((commit, 0)) => format!("green at {commit}, the tip"),
        Ok((commit, 1)) => format!("green at {commit}, 1 commit behind the tip"),
        Ok((commit, behind)) => format!("green at {commit}, {behind} commits behind the tip"),
        Err(error) => format!("green not read: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use ignite_core::fakes::FakeHub;
    use ignite_core::traits::Error;

    use super::*;

    fn section(green: Option<GreenAt>) -> Vec<String> {
        TipRoundSection {
            hub: Arc::new(FakeHub::default()),
            clock: Arc::new(ignite_core::fakes::FakeClock::new(
                ignite_core::time::Timestamp::EPOCH,
            )),
            green,
        }
        .lines()
    }

    #[test]
    fn status_names_the_first_deferred_commit_and_off_machine() {
        use ignite_core::config::Os;
        use ignite_core::tipround::{DeferredPlatform, PlatformVerification, TipCoverage};

        let hub = Arc::new(FakeHub::default());
        hub.set_tip_coverage(TipCoverage {
            platforms: [(
                Os::Windows,
                PlatformVerification {
                    through: Commit::new("ccc1234").unwrap(),
                    deferred: Some(DeferredPlatform {
                        since: Commit::new("bbb1234").unwrap(),
                        last_good: Commit::new("aaa1234").unwrap(),
                        families: std::collections::BTreeSet::new(),
                        owed_since: std::collections::BTreeMap::new(),
                        swept: std::collections::BTreeMap::new(),
                    }),
                },
            )]
            .into(),
            off_machines: [(Os::Windows, vec!["cygnus".to_owned()])].into(),
            unavailable_machines: [(Os::Windows, vec!["cygnus".to_owned()])].into(),
            ..TipCoverage::default()
        });
        assert_eq!(
            TipRoundSection {
                hub,
                clock: Arc::new(ignite_core::fakes::FakeClock::new(
                    ignite_core::time::Timestamp::EPOCH,
                )),
                green: None,
            }
            .lines(),
            [
                "none recorded",
                "windows checks have not run since bbb1234: cygnus is off",
            ]
        );
    }

    fn gap(families: &[(&str, Option<i64>)]) -> ignite_core::tipround::TipCoverage {
        use ignite_core::config::Os;
        use ignite_core::time::Timestamp;
        use ignite_core::tipround::{DeferredPlatform, PlatformVerification, TipCoverage};
        TipCoverage {
            platforms: [(
                Os::Macos,
                PlatformVerification {
                    through: Commit::new("ccc1234").unwrap(),
                    deferred: Some(DeferredPlatform {
                        since: Commit::new("bbb1234").unwrap(),
                        last_good: Commit::new("aaa1234").unwrap(),
                        families: families
                            .iter()
                            .map(|(name, _)| (*name).to_owned())
                            .collect(),
                        owed_since: families
                            .iter()
                            .filter_map(|(name, at)| {
                                at.map(|at| ((*name).to_owned(), Timestamp::from_millis(at)))
                            })
                            .collect(),
                        swept: std::collections::BTreeMap::new(),
                    }),
                },
            )]
            .into(),
            ..TipCoverage::default()
        }
    }

    /// `ignite status` once named only the gap's first commit, so nobody could tell which
    /// families kept a platform unverified for days.
    #[test]
    fn status_names_each_owed_family_and_how_long_it_has_been_owed() {
        use ignite_core::time::Timestamp;
        let day = 86_400_000;
        let coverage = gap(&[
            ("counts", Some(0)),
            ("native-ios", Some(2 * day)),
            ("native-app", None),
        ]);
        assert_eq!(
            coverage
                .warnings(Timestamp::from_millis(3 * day))
                .collect::<Vec<_>>(),
            [
                "macos checks have been unverified since bbb1234: owed by native-app (over a day), \
              counts (3 days), native-ios (24 hours)"
            ]
        );
    }

    #[test]
    fn a_platform_with_no_machine_that_can_verify_names_its_machines() {
        use ignite_core::config::Os;
        use ignite_core::time::Timestamp;
        let mut coverage = gap(&[]);
        coverage
            .unavailable_machines
            .insert(Os::Macos, vec!["jarvis".to_owned()]);
        assert_eq!(
            coverage.warnings(Timestamp::EPOCH).collect::<Vec<_>>(),
            [
                "macos checks have not run since bbb1234: no macos machine can verify tips \
              (jarvis: off, silent for 30 minutes or stuck)"
            ]
        );
    }

    #[test]
    fn a_platform_with_no_registered_machine_has_no_warning() {
        use ignite_core::config::Os;
        use ignite_core::time::Timestamp;
        let mut coverage = gap(&[("counts", None)]);
        coverage.unregistered.insert(Os::Macos);
        assert_eq!(coverage.warnings(Timestamp::EPOCH).count(), 0);
        coverage.unregistered.clear();
        assert_eq!(coverage.warnings(Timestamp::EPOCH).count(), 1);
    }

    #[test]
    fn status_says_where_green_is_beside_the_tip_round() {
        let at = Commit::new("abc1234").unwrap();
        assert_eq!(section(None), ["none recorded"]);
        let behind: GreenAt = Arc::new(move || Ok((at.clone(), 3)));
        assert_eq!(
            section(Some(behind)),
            [
                "none recorded",
                "green at abc1234, 3 commits behind the tip"
            ]
        );
        let missing: GreenAt = Arc::new(|| Err(Error::NotFound("green".to_owned())));
        assert!(section(Some(missing))[1].starts_with("green not read: "));
    }
}
