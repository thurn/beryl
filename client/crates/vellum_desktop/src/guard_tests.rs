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
    observe(&mut disk, 1_000, Duration::ZERO, true).unwrap();
    assert!(disk.launches.launches[0].ran);
}

#[test]
fn a_pending_version_at_launch_is_marked_bad_and_current_runs() {
    let mut disk = installed();
    disk.versions.insert("ddd".into(), Version::Ready);
    let accepted = vellum_update::Accepted {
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

/// [`installed`], where the updater accepted `ddd` at serial 42 in an earlier run and its
/// folder is in the state `ddd`.
fn downloaded(ddd: Version) -> FakeDisk {
    let mut disk = installed();
    disk.versions.insert("ddd".into(), ddd);
    if let Some(current) = &mut disk.current {
        current.accepted = Some(vellum_update::Accepted {
            serial: 42,
            sha: "ddd".into(),
            manifest: "00".repeat(32),
        });
    }
    disk
}

#[test]
fn a_ready_download_never_swapped_to_runs_on_trial_at_launch() {
    let mut disk = downloaded(Version::Ready);
    let guarded = guard(&mut disk, &SEED, None, 1_000);
    assert_eq!(guarded.run, version("ddd"));
    assert_eq!(guarded.fallback, Some(version("ccc")));
    let current = disk.current.as_ref().unwrap();
    assert_eq!(current.pending.as_deref(), Some("ddd"));
    assert_eq!(
        current.current, "ccc",
        "it becomes current only after its trial"
    );
    assert_eq!(disk.launches.launches[0].commit.as_deref(), Some("ddd"));

    // The trial crashed: the next launch marks it bad and runs `ccc` with no trial.
    let guarded = guard(&mut disk, &SEED, None, 2_000);
    assert_eq!(guarded.run, version("ccc"));
    assert_eq!(guarded.fallback, None);
    assert_eq!(disk.current.as_ref().unwrap().bad, ["ddd"]);
}

#[test]
fn a_download_that_is_incomplete_bad_or_not_newer_does_not_run() {
    for ddd in [Version::Missing, Version::Incompatible] {
        let mut disk = downloaded(ddd);
        assert_eq!(launch(&mut disk, 1_000), version("ccc"), "{ddd:?}");
        assert_eq!(disk.current.as_ref().unwrap().pending, None);
    }
    let mut bad = downloaded(Version::Ready);
    bad.current.as_mut().unwrap().mark_bad("ddd");
    assert_eq!(launch(&mut bad, 1_000), version("ccc"));
    let mut older = downloaded(Version::Ready);
    older.current.as_mut().unwrap().serial = 42;
    assert_eq!(launch(&mut older, 1_000), version("ccc"));
    let newer_seed = SeedFacts {
        serial: 43,
        sha: None,
    };
    let mut beaten = downloaded(Version::Ready);
    assert_eq!(guard(&mut beaten, &newer_seed, None, 1_000).run, Run::Seed);
    assert_eq!(beaten.current.as_ref().unwrap().pending, None);
}

#[test]
fn a_ready_download_runs_on_trial_over_the_seed_current_json_names() {
    let seed = SeedFacts {
        serial: 40,
        sha: Some("sss".into()),
    };
    let mut disk = downloaded(Version::Ready);
    let current = disk.current.as_mut().unwrap();
    current.current = "sss".into();
    current.serial = 40;
    let guarded = guard(&mut disk, &seed, None, 1_000);
    assert_eq!(guarded.run, version("ddd"));
    assert_eq!(guarded.fallback, Some(Run::Seed));
}

#[test]
fn no_trial_runs_while_launches_are_crashing() {
    let mut disk = downloaded(Version::Ready);
    for at in 0..3 {
        disk.launches.push(vellum_update::Launch {
            started_ms: at,
            commit: Some("ccc".into()),
            seed: false,
            ran: false,
        });
    }
    let guarded = guard(&mut disk, &SEED, None, 1_000);
    assert_eq!(guarded.run, version("bbb"));
    assert_eq!(guarded.fallback, None);
}

#[test]
fn a_trial_that_cannot_be_loaded_is_marked_bad() {
    let mut disk = downloaded(Version::Ready);
    assert_eq!(launch(&mut disk, 1_000), version("ddd"));
    abandon_trial(&mut disk, "ddd", "no library");
    let current = disk.current.as_ref().unwrap();
    assert_eq!(current.pending, None);
    assert_eq!(current.bad, ["ddd"]);
    assert_eq!(launch(&mut disk, 2_000), version("ccc"));
}

#[test]
fn three_quick_crashes_fall_to_previous_then_the_seed() {
    let mut disk = installed();
    // Each launch survives the ten-second swap trial, then exits in the first minute.
    let expected = [
        version("ccc"),
        version("ccc"),
        version("ccc"),
        version("bbb"),
        version("bbb"),
        version("bbb"),
        Run::Seed,
        Run::Seed,
        Run::Seed,
    ];
    for (index, expected) in expected.into_iter().enumerate() {
        let now = index as u64 * 60_000;
        assert_eq!(launch(&mut disk, now), expected, "launch {index}");
        observe(&mut disk, now, Duration::from_millis(59_999), false).unwrap();
    }
    let seeds: Vec<bool> = disk.launches.launches.iter().map(|l| l.seed).collect();
    assert_eq!(seeds[6..], [true, true, true]);
    // A launch that survives a full minute ends the run of crashes.
    observe(&mut disk, 8 * 60_000, Duration::from_secs(60), false).unwrap();
    assert_eq!(launch(&mut disk, 9 * 60_000), version("ccc"));
}

#[test]
fn a_short_clean_quit_breaks_the_run_of_crashes() {
    let mut disk = installed();
    launch(&mut disk, 0);
    launch(&mut disk, 1);
    observe(&mut disk, 1, Duration::from_secs(1), true).unwrap();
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
fn a_revoked_seed_runs_only_when_needed_for_recovery() {
    let mut disk = installed();
    let seed = SeedFacts {
        serial: 42,
        sha: Some("eee".into()),
    };
    disk.current.as_mut().unwrap().mark_bad("eee");
    assert_eq!(guard(&mut disk, &seed, None, 0).run, version("ccc"));
    disk.versions.insert("ccc".into(), Version::Incompatible);
    assert_eq!(guard(&mut disk, &seed, None, 1).run, version("bbb"));
    disk.current.as_mut().unwrap().mark_bad("bbb");
    assert_eq!(guard(&mut disk, &seed, None, 2).run, Run::Seed);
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
    let layout = vellum_update::Layout::new(scratch.path());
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

    let cards = layout.version(sha).join("card-store.tsv");
    std::fs::write(&cards, b"altered").unwrap();
    assert_eq!(guard(&mut files, &SEED, None, 300).run, Run::Seed);

    std::fs::write(cards, b"cards").unwrap();
    let path = layout.current_file();
    let mut current = Current::read(&path).unwrap().unwrap();
    current.mark_bad(sha);
    current.write(&path).unwrap();
    let error = files
        .validator
        .validate(&crate::library::Source::Version(sha.into()))
        .unwrap_err();
    assert!(error.contains("marked bad"), "{error}");
    assert_eq!(guard(&mut files, &SEED, None, 400).run, Run::Seed);
}
