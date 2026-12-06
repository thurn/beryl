use std::collections::BTreeMap;

use super::*;

/// The update folder in memory: `current.json`, the launch log, and the versions on disk.
#[derive(Default)]
struct FakeDisk {
    current: Option<Current>,
    unreadable: bool,
    launches: Launches,
    versions: BTreeMap<String, Version>,
}

impl Disk for FakeDisk {
    fn read_current(&self) -> Result<Option<Current>, String> {
        if self.unreadable {
            return Err("broken".into());
        }
        Ok(self.current.clone())
    }

    fn write_current(&mut self, current: &Current) -> Result<(), String> {
        self.current = Some(current.clone());
        self.unreadable = false;
        Ok(())
    }

    fn read_launches(&self) -> Launches {
        self.launches.clone()
    }

    fn write_launches(&mut self, launches: &Launches) -> Result<(), String> {
        self.launches = launches.clone();
        Ok(())
    }

    fn version(&self, sha: &str) -> Version {
        self.versions.get(sha).copied().unwrap_or(Version::Missing)
    }
}

const SEED: SeedFacts = SeedFacts {
    serial: 40,
    sha: None,
};

/// An update folder running `ccc` at serial 41 after `bbb`, both on disk.
fn installed() -> FakeDisk {
    let mut current = Current::new("ccc".into(), 41, "public".into());
    current.previous = Some("bbb".into());
    FakeDisk {
        current: Some(current),
        versions: [("bbb", Version::Ready), ("ccc", Version::Ready)]
            .map(|(sha, version)| (sha.to_owned(), version))
            .into(),
        ..FakeDisk::default()
    }
}

/// A launch at `now` with no channel flag.
fn launch(disk: &mut FakeDisk, now: u64) -> Run {
    guard(disk, &SEED, None, now).run
}

fn version(sha: &str) -> Run {
    Run::Version(sha.into())
}

#[test]
fn a_launch_runs_current_and_is_logged_until_it_has_run() {
    let mut disk = installed();
    let guarded = guard(&mut disk, &SEED, None, 1_000);
    assert_eq!(guarded.run, version("ccc"));
    assert!(guarded.notes.is_empty(), "{:?}", guarded.notes);
    let logged = &disk.launches.launches;
    assert_eq!(logged.len(), 1);
    assert_eq!(logged[0].commit.as_deref(), Some("ccc"));
    assert!(!logged[0].ran);
    mark_ran(&mut disk, 1_000).unwrap();
    assert!(disk.launches.launches[0].ran);
}

#[test]
fn a_pending_version_at_launch_is_marked_bad_and_current_runs() {
    let mut disk = installed();
    disk.versions.insert("ddd".into(), Version::Ready);
    let accepted = beryl_update::Accepted {
        serial: 42,
        sha: "ddd".into(),
        manifest: "00".repeat(32),
    };
    if let Some(current) = &mut disk.current {
        current.pending = Some("ddd".into());
        current.accepted = Some(accepted.clone());
    }
    assert_eq!(launch(&mut disk, 1_000), version("ccc"));
    let current = disk.current.as_ref().unwrap();
    assert_eq!(current.pending, None);
    assert_eq!(current.bad, ["ddd"]);
    assert_eq!(current.current, "ccc");
    assert_eq!(
        current.accepted.as_ref(),
        Some(&accepted),
        "the crash fallback keeps the serial the updater accepted"
    );
}

#[test]
fn three_quick_crashes_fall_to_previous_then_the_seed() {
    let mut disk = installed();
    // Three launches of `ccc` that never ran ten seconds.
    for now in 0..3 {
        assert_eq!(launch(&mut disk, now), version("ccc"), "launch {now}");
    }
    // Then three of `previous`.
    for now in 3..6 {
        assert_eq!(launch(&mut disk, now), version("bbb"), "launch {now}");
    }
    // Then the seed, for as long as launches keep crashing.
    for now in 6..9 {
        assert_eq!(launch(&mut disk, now), Run::Seed, "launch {now}");
    }
    let seeds: Vec<bool> = disk.launches.launches.iter().map(|l| l.seed).collect();
    assert_eq!(seeds[6..], [true, true, true]);
    // A launch that runs for ten seconds ends the run of crashes.
    mark_ran(&mut disk, 8).unwrap();
    assert_eq!(launch(&mut disk, 9), version("ccc"));
}

#[test]
fn a_launch_that_ran_breaks_the_run_of_crashes() {
    let mut disk = installed();
    launch(&mut disk, 0);
    launch(&mut disk, 1);
    mark_ran(&mut disk, 1).unwrap();
    launch(&mut disk, 2);
    launch(&mut disk, 3);
    assert_eq!(
        launch(&mut disk, 4),
        version("ccc"),
        "only two crashes in a row before this launch"
    );
}

#[test]
fn crashes_with_a_bad_or_missing_previous_go_straight_to_the_seed() {
    let mut disk = installed();
    if let Some(current) = &mut disk.current {
        current.bad.push("bbb".into());
    }
    for now in 0..3 {
        launch(&mut disk, now);
    }
    assert_eq!(launch(&mut disk, 3), Run::Seed);

    let mut disk = installed();
    disk.versions.remove("bbb");
    for now in 0..3 {
        launch(&mut disk, now);
    }
    assert_eq!(launch(&mut disk, 3), Run::Seed);
}

#[test]
fn a_bad_version_is_never_run() {
    let mut disk = installed();
    if let Some(current) = &mut disk.current {
        current.bad.push("ccc".into());
    }
    assert_eq!(launch(&mut disk, 0), version("bbb"));
    if let Some(current) = &mut disk.current {
        current.bad.push("bbb".into());
    }
    assert_eq!(launch(&mut disk, 1), Run::Seed);
}

#[test]
fn a_missing_or_unreadable_current_json_runs_the_seed() {
    let mut disk = installed();
    disk.current = None;
    assert_eq!(launch(&mut disk, 0), Run::Seed);
    let mut disk = installed();
    disk.unreadable = true;
    assert_eq!(launch(&mut disk, 0), Run::Seed);
    let mut disk = installed();
    disk.versions.insert("ccc".into(), Version::Incompatible);
    assert_eq!(launch(&mut disk, 0), Run::Seed);
}

#[test]
fn a_seed_with_a_higher_serial_wins() {
    let mut disk = installed();
    let newer = SeedFacts {
        serial: 42,
        sha: Some("eee".into()),
    };
    assert_eq!(guard(&mut disk, &newer, None, 0).run, Run::Seed);
    let older = SeedFacts {
        serial: 41,
        sha: Some("eee".into()),
    };
    assert_eq!(guard(&mut disk, &older, None, 1).run, version("ccc"));
    assert_eq!(
        disk.launches.launches[0].commit.as_deref(),
        Some("eee"),
        "the log names the seed's commit"
    );
}

#[test]
fn the_channel_flag_is_written_and_the_launch_goes_on() {
    let mut disk = installed();
    assert_eq!(
        guard(&mut disk, &SEED, Some("canary"), 0).run,
        version("ccc")
    );
    assert_eq!(disk.current.as_ref().unwrap().channel, "canary");

    // A new install has no current.json: one naming the seed is written.
    let mut disk = FakeDisk::default();
    let seed = SeedFacts {
        serial: 40,
        sha: Some("eee".into()),
    };
    let guarded = guard(&mut disk, &seed, Some("canary"), 0);
    assert_eq!(guarded.run, Run::Seed);
    assert!(guarded.notes.is_empty(), "{:?}", guarded.notes);
    let current = disk.current.as_ref().unwrap();
    assert_eq!(
        (
            current.current.as_str(),
            current.serial,
            current.channel.as_str()
        ),
        ("eee", 40, "canary")
    );
    assert_eq!(
        guard(&mut disk, &seed, None, 1).run,
        Run::Seed,
        "the next launch still runs the seed, and quietly"
    );
}

#[test]
fn real_files_refuse_unsigned_or_altered_versions_and_accept_signed_ones() {
    use crate::support::{self, SignedSpec};

    let scratch = support::Scratch::new("guard-files");
    let layout = beryl_update::Layout::new(scratch.path());
    let signer = support::TestSigner::new(44);
    let sha = "7777777signed";
    support::install_signed_version(
        scratch.path(),
        &SignedSpec {
            dir_sha: sha,
            manifest_sha: sha,
            serial: 45,
            interface_major: crate::ffi::INTERFACE_MAJOR,
            platform: support::PLATFORM,
            library: support::stub_ok(),
            extra_base: &[("card-store.tsv", b"cards")],
        },
        &signer,
    );
    Current::new(sha.into(), 45, "public".into())
        .write(&layout.current_file())
        .unwrap();

    // With the matching key, the guard selects the signed version.
    let mut files = Files {
        validator: Validator::with_keys(layout.clone(), signer.keys()),
    };
    assert_eq!(guard(&mut files, &SEED, None, 100).run, version(sha));

    // Without the key (production with empty key) or when a base file is altered, the guard
    // refuses the downloaded version and falls back to the seed.
    let mut prod_files = Files {
        validator: Validator::production(layout.clone()),
    };
    assert_eq!(guard(&mut prod_files, &SEED, None, 200).run, Run::Seed);

    std::fs::write(layout.version(sha).join("card-store.tsv"), b"altered").unwrap();
    assert_eq!(guard(&mut files, &SEED, None, 300).run, Run::Seed);
}
