//! Tests that a cold start deletes old versions and stored files through the shipped launch
//! path ([`crate::load`]) and keeps every version `current.json` needs.

use std::fs;
use std::path::Path;

use vellum_update::{Accepted, Current, Layout};

use crate::client::{Client, Start};
use crate::ffi::INTERFACE_MAJOR;
use crate::library::{Source, Validator};
use crate::support::{self, SignedSpec, TestSigner};
use crate::wake::WakeCell;
use crate::{Options, collect, load};

/// The version that launches. The stub library reports `support::STUB_COMMIT` as its build, and the
/// load refuses a library whose build is not its manifest's commit, so this version is named by it.
/// It sorts before the other versions, which keeps the expected folder order below.
const CURRENT: &str = support::STUB_COMMIT;
const PREVIOUS: &str = "bbbb2222previous";
const ACCEPTED: &str = "cccc3333accepted";
const OLD: &str = "dddd4444old";
/// A stored file that no version lists.
const STRAY: &str = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";

/// Installs a signed version `sha` of the working stub library with one asset of its own, and
/// puts every file its manifest lists into the store, as the updater leaves them.
fn install(scratch: &Path, validator: &Validator, signer: &TestSigner, sha: &str, serial: u64) {
    let asset = format!("asset of {sha}");
    support::install_signed_version(
        scratch,
        &SignedSpec {
            dir_sha: sha,
            manifest_sha: sha,
            serial,
            interface_major: INTERFACE_MAJOR,
            platform: support::PLATFORM,
            library: support::stub_ok(),
            extra_base: &[("assets/own.txt", asset.as_bytes())],
        },
        signer,
    );
    let layout = validator.layout();
    fs::create_dir_all(layout.store()).unwrap();
    for hash in validator.manifest_files(sha).unwrap() {
        fs::write(layout.stored(&hash), "stored").unwrap();
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn current_json(layout: &Layout, accepted: &str) {
    let mut current = Current::new(CURRENT.into(), 3, "public".into());
    current.previous = Some(PREVIOUS.into());
    current.accepted = Some(Accepted {
        serial: 4,
        sha: accepted.into(),
        manifest: String::new(),
    });
    current.write(&layout.current_file()).unwrap();
}

#[test]
fn a_cold_start_deletes_unused_versions_and_stored_files_and_still_launches() {
    let scratch = support::Scratch::new("collect-launch");
    let layout = Layout::new(scratch.path());
    let signer = TestSigner::new(21);
    let validator = Validator::with_keys(layout.clone(), signer.keys());
    for (sha, serial) in [(PREVIOUS, 2), (CURRENT, 3), (ACCEPTED, 4), (OLD, 1)] {
        install(scratch.path(), &validator, &signer, sha, serial);
    }
    fs::write(layout.stored(STRAY), "stray").unwrap();
    current_json(&layout, ACCEPTED);
    let kept: Vec<String> = [PREVIOUS, CURRENT, ACCEPTED]
        .iter()
        .flat_map(|sha| validator.manifest_files(sha).unwrap())
        .collect();
    let old_asset = validator
        .manifest_files(OLD)
        .unwrap()
        .into_iter()
        .find(|hash| !kept.contains(hash))
        .expect("the old version has an asset no kept version lists");

    let loaded = load(&validator, &Options::default(), true).expect("launch");

    assert_eq!(loaded.version.source, Source::Version(CURRENT.into()));
    assert_eq!(names(&layout.versions()), [CURRENT, PREVIOUS, ACCEPTED]);
    let store = names(&layout.store());
    for hash in &kept {
        assert!(store.contains(hash), "kept file {hash} was deleted");
    }
    assert!(
        !store.contains(&old_asset),
        "the old version's asset survived"
    );
    assert!(
        !store.iter().any(|name| name == STRAY),
        "the stray file survived"
    );
    let mut client = Client::start(
        &loaded.api,
        &Start {
            data_dir: scratch.path(),
            version_dir: loaded.version.located.version_dir.as_deref(),
            fixture: None,
            display_hz: 60.0,
            wake: WakeCell::leak(|| {}),
            handoff: None,
            channel: None,
        },
    )
    .expect("start the loaded version");
    client.offscreen(800, 600).expect("attach offscreen");
    let _ = client.frame(0, true);
    assert!(!client.failed());
    client.close();
}

#[test]
fn an_accepted_version_still_downloading_keeps_the_store() {
    let scratch = support::Scratch::new("collect-building");
    let layout = Layout::new(scratch.path());
    let signer = TestSigner::new(22);
    let validator = Validator::with_keys(layout.clone(), signer.keys());
    for (sha, serial) in [(PREVIOUS, 2), (CURRENT, 3), (OLD, 1)] {
        install(scratch.path(), &validator, &signer, sha, serial);
    }
    // The accepted version's files are downloaded, but its folder is not built yet.
    fs::write(layout.stored(STRAY), "downloaded").unwrap();
    current_json(&layout, ACCEPTED);

    collect::collect(&validator, &Source::Version(CURRENT.into()));

    assert_eq!(names(&layout.versions()), [CURRENT, PREVIOUS]);
    assert!(layout.stored(STRAY).exists());
}

#[test]
fn a_version_without_a_folder_lists_nothing() {
    let scratch = support::Scratch::new("collect-seed");
    let layout = Layout::new(scratch.path());
    let signer = TestSigner::new(23);
    let validator = Validator::with_keys(layout.clone(), signer.keys());
    install(scratch.path(), &validator, &signer, CURRENT, 3);
    install(scratch.path(), &validator, &signer, OLD, 1);
    fs::write(layout.stored(STRAY), "stray").unwrap();
    // The seed ran before `current`, so `previous` names a commit with no folder here.
    current_json(&layout, CURRENT);

    collect::collect(&validator, &Source::Version(CURRENT.into()));

    assert_eq!(names(&layout.versions()), [CURRENT]);
    assert!(!layout.stored(STRAY).exists());
    for hash in validator.manifest_files(CURRENT).unwrap() {
        assert!(layout.stored(&hash).exists());
    }
}
