//! Choosing the version to run: the one `current.json` names, or the seed.

use crate::current::Current;
use crate::paths::is_name;

/// The seed version: the one the installed app carries, inside the app bundle on macOS and
/// beside the host on Windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seed {
    /// The serial in the seed's manifest.
    pub serial: u64,
}

/// What the caller found of a version named in `current.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    /// Its folder is complete and this host can run it.
    Ready,
    /// Its folder is missing or has no manifest.
    Missing,
    /// It is there, but this host cannot run it.
    Incompatible,
}

/// Why [`select`] chose the seed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// There is no `current.json`.
    NoFile,
    /// `current.json` could not be read; the text says why.
    Unreadable(String),
    /// The version `current.json` names is not on disk, or its name is not a valid one.
    Missing,
    /// The version `current.json` names cannot run with this host.
    Incompatible,
    /// The version `current.json` names is in its `bad` list: it crashed or failed to start
    /// before, and is never run again.
    Bad,
    /// The seed's serial is higher than the current version's: the app was reinstalled with a
    /// newer release than the last update.
    SeedNewer,
}

/// The version to run.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    /// The version `current.json` names.
    Current(Current),
    /// The seed, for the reason given.
    Seed(Reason),
}

/// Chooses the version to run from `read`, the result of [`Current::read`], and the installed
/// `seed`. `version` says whether a version named in `current.json` is on disk and runs with
/// this host. The seed runs when the file is missing or unreadable, when the version it names
/// is in its `bad` list, missing or incompatible, or when the seed's serial is higher.
pub fn select(
    read: Result<Option<Current>, String>,
    seed: &Seed,
    version: impl FnOnce(&str) -> Version,
) -> Choice {
    let current = match read {
        Ok(Some(current)) => current,
        Ok(None) => return Choice::Seed(Reason::NoFile),
        Err(error) => return Choice::Seed(Reason::Unreadable(error)),
    };
    if !is_name(&current.current) {
        return Choice::Seed(Reason::Missing);
    }
    if current.is_bad(&current.current) {
        return Choice::Seed(Reason::Bad);
    }
    match version(&current.current) {
        Version::Missing => Choice::Seed(Reason::Missing),
        Version::Incompatible => Choice::Seed(Reason::Incompatible),
        Version::Ready if seed.serial > current.serial => Choice::Seed(Reason::SeedNewer),
        Version::Ready => Choice::Current(current),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Map;

    use super::*;
    use crate::current::FORMAT;

    fn current(serial: u64) -> Current {
        Current {
            format: FORMAT,
            current: "aaa".into(),
            previous: None,
            pending: None,
            bad: Vec::new(),
            serial,
            channel: "public".into(),
            accepted: None,
            extra: Map::new(),
        }
    }

    const SEED: Seed = Seed { serial: 40 };

    #[test]
    fn runs_the_current_version_when_it_is_ready_and_not_older() {
        let choice = select(Ok(Some(current(41))), &SEED, |sha| {
            assert_eq!(sha, "aaa");
            Version::Ready
        });
        assert_eq!(choice, Choice::Current(current(41)));
        let same = select(Ok(Some(current(40))), &SEED, |_| Version::Ready);
        assert_eq!(same, Choice::Current(current(40)));
    }

    #[test]
    fn runs_the_seed_for_each_rule() {
        let ready = |_: &str| Version::Ready;
        assert_eq!(select(Ok(None), &SEED, ready), Choice::Seed(Reason::NoFile));
        assert_eq!(
            select(Err("broken".into()), &SEED, ready),
            Choice::Seed(Reason::Unreadable("broken".into()))
        );
        assert_eq!(
            select(Ok(Some(current(41))), &SEED, |_| Version::Missing),
            Choice::Seed(Reason::Missing)
        );
        assert_eq!(
            select(Ok(Some(current(41))), &SEED, |_| Version::Incompatible),
            Choice::Seed(Reason::Incompatible)
        );
        assert_eq!(
            select(Ok(Some(current(39))), &SEED, ready),
            Choice::Seed(Reason::SeedNewer)
        );
        let mut outside = current(41);
        outside.current = "../../elsewhere".into();
        assert_eq!(
            select(Ok(Some(outside)), &SEED, ready),
            Choice::Seed(Reason::Missing)
        );
        let mut bad = current(41);
        bad.bad.push("aaa".into());
        assert_eq!(
            select(Ok(Some(bad)), &SEED, ready),
            Choice::Seed(Reason::Bad)
        );
    }
}
