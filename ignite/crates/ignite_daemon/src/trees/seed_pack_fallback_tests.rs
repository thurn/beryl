//! Tests for probing build packs and falling back to a newer commit (such as `repository.green`)
//! when a stale saved branch's pack is oversized or missing on the mirror.

use super::*;

#[test]
fn probe_checks_pack_fit_without_extracting() {
    let f = Fixture::new("probe-fit", true, RUSTC);
    let url = format!("file://{}", f.mirror.display());
    let required = ["engine/crates/**".to_owned()];
    let dirs = ["engine/target".to_owned(), "ignite/target".to_owned()];
    let probe_with = |free: &'static (dyn Fn(&Path) -> Option<u64> + Sync),
                      built: Option<&Commit>| {
        super::super::outside::probe(&Pack {
            url: &url,
            checkout: &f.clone,
            dirs: &dirs,
            rustc: RUSTC,
            cargo_home: &f.cargo_home,
            home: &f.home,
            built,
            required: &required,
            free,
            fallback: None,
        })
        .unwrap()
    };

    // Fits when leaving out `ignite/target`, without creating any target dir in the checkout.
    let fits = probe_with(&|_| Some(24 * GB), None);
    let PackProbe::Fits {
        commit, shortfall, ..
    } = fits
    else {
        panic!("expected pack fit: {fits:?}");
    };
    assert_eq!(commit, f.packed);
    assert!(shortfall.is_some());
    assert!(!f.clone.join("engine/target").exists());

    // Fails when even `engine/target` plus margin does not fit.
    let too_small = probe_with(&|_| Some(10 * GB), None);
    assert!(
        matches!(too_small, PackProbe::Unusable(ref reason) if reason.contains("engine/target") || reason.contains("free")),
        "{too_small:?}"
    );

    // Already up to date when the checkout's build is at the pack's commit.
    let up_to_date = probe_with(&|_| Some(10 * GB), Some(&f.packed));
    assert!(
        matches!(up_to_date, PackProbe::UpToDate { .. }),
        "{up_to_date:?}"
    );
}

/// Builds a pack for `packed` at `donor` with explicit unpacked `sizes` in `cloud-pack.json`.
fn serve_pack_with_sizes(
    donor: &Path,
    dir: &Path,
    mirror: &Path,
    packed: &Commit,
    sizes: &[(&str, u64)],
) {
    let donor_home = dir.join("donor-cargo-home");
    let fingerprint = donor.join("engine/target/debug/.fingerprint/kept-0123");
    fs::create_dir_all(&fingerprint).unwrap();
    let kept = format!("{}/src/kept.rs", donor.display());
    fs::write(fingerprint.join("dep-lib-kept"), dep_info(&[&kept])).unwrap();
    write(&donor.join("engine/target/debug/libkept.rlib"), "lib");
    write(&donor.join("ignite/target/debug/ignite"), "binary");
    let mut paths: Vec<String> = git(donor, &["ls-files"])
        .lines()
        .map(str::to_owned)
        .collect();
    paths.extend(["", "src"].map(str::to_owned));
    paths.sort();
    let times: Vec<(String, u64)> = paths.into_iter().map(|p| (p, RECORDED)).collect();
    let manifest = serde_json::json!({
        "version": 1,
        "commit": packed.as_str(),
        "root": donor.display().to_string(),
        "cargo_home": donor_home.display().to_string(),
        "rustc": RUSTC,
        "times": times,
        "sizes": sizes,
    });
    fs::write(donor.join(MANIFEST), manifest.to_string()).unwrap();
    let out = Command::new("sh")
        .env("COPYFILE_DISABLE", "1")
        .current_dir(donor)
        .args([
            "-c",
            "tar --format ustar -c -f - cloud-pack.json engine/target ignite/target | zstd -3 -q -c",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    fs::remove_file(donor.join(MANIFEST)).unwrap();
    let name = name(packed);
    let part_name = format!("{name}.part-00");
    fs::write(mirror.join(&part_name), &out.stdout).unwrap();
    fs::write(
        mirror.join(format!("{name}.parts")),
        format!("{part_name} {}\n", out.stdout.len()),
    )
    .unwrap();
}

/// Sets up a donor + clone where `saved_branch` forks from `old_base` while `green` advances
/// `main`. The clone checks out `saved_branch` while keeping `green` in its object store.
fn stale_saved_branch_fixture(
    name: &str,
    serve_old_pack: bool,
) -> (PathBuf, PathBuf, PathBuf, PathBuf, Commit, Commit) {
    let dir = scratch(name);
    let donor = dir.join("donor");
    fs::create_dir_all(&donor).unwrap();
    git(&donor, &["init", "--quiet", "-b", "main"]);
    git(&donor, &["config", "user.name", "Test"]);
    git(&donor, &["config", "user.email", "test@example.com"]);
    write(
        &donor.join(".gitignore"),
        "engine/target/\nignite/target/\n",
    );
    write(&donor.join("src/kept.rs"), "pub fn kept() -> i32 { 1 }\n");
    write(&donor.join("src/changed.rs"), "pub fn v() -> i32 { 1 }\n");
    let old_base = commit(&donor, "old base");

    let mirror = dir.join("mirror");
    fs::create_dir_all(&mirror).unwrap();
    if serve_old_pack {
        // Oversized old pack: `engine/target` alone is 25 GB (+ 4 GB margin = 29 GB).
        serve_pack_with_sizes(
            &donor,
            &dir,
            &mirror,
            &old_base,
            &[("engine/target", 25 * GB), ("ignite/target", 4 * GB)],
        );
    }

    // Advance `main` to a newer `green` commit whose pack shrank to 8 GB + 2 GB.
    write(&donor.join("src/green.rs"), "pub fn green() -> i32 { 2 }\n");
    let green = commit(&donor, "green");
    serve_pack_with_sizes(
        &donor,
        &dir,
        &mirror,
        &green,
        &[("engine/target", 8 * GB), ("ignite/target", 2 * GB)],
    );

    // Create a saved ticket branch forked from `old_base`.
    git(
        &donor,
        &["checkout", "--quiet", "-b", "saved", old_base.as_str()],
    );
    write(&donor.join("src/changed.rs"), "pub fn v() -> i32 { 99 }\n");
    let saved = commit(&donor, "saved work");

    let clone = dir.join("clone");
    git(
        &dir,
        &[
            "clone",
            "--quiet",
            donor.to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    );
    git(&clone, &["checkout", "--quiet", saved.as_str()]);
    let cargo_home = dir.join("cargo-home");
    let home = dir.join("home");
    fs::create_dir_all(&cargo_home).unwrap();
    fs::create_dir_all(&home).unwrap();
    (mirror, clone, cargo_home, home, old_base, green)
}

#[test]
fn stale_saved_branch_oversized_pack_falls_back_to_green() {
    let (mirror, clone, cargo_home, home, _old_base, green) =
        stale_saved_branch_fixture("fallback-oversized", true);
    let url = format!("file://{}", mirror.display());
    let dirs = ["engine/target".to_owned(), "ignite/target".to_owned()];
    let required = ["engine/crates/**".to_owned()];
    let free = |_: &Path| Some(20 * GB);

    // Without fallback, HEAD's ancestor pack (25 GB + 4 GB margin) fails disk fit on 20 GB free.
    let without_fallback = super::super::outside::probe(&Pack {
        url: &url,
        checkout: &clone,
        dirs: &dirs,
        rustc: RUSTC,
        cargo_home: &cargo_home,
        home: &home,
        built: None,
        required: &required,
        free: &free,
        fallback: None,
    })
    .unwrap();
    assert!(
        matches!(without_fallback, PackProbe::Unusable(ref reason) if reason.contains("free")),
        "{without_fallback:?}"
    );

    // With `green` as fallback, probe finds the smaller green pack and reports it fits.
    let with_fallback = super::super::outside::probe(&Pack {
        url: &url,
        checkout: &clone,
        dirs: &dirs,
        rustc: RUSTC,
        cargo_home: &cargo_home,
        home: &home,
        built: None,
        required: &required,
        free: &free,
        fallback: Some(&green),
    })
    .unwrap();
    assert_eq!(
        with_fallback,
        PackProbe::Fits {
            commit: green.clone(),
            behind: 0,
            shortfall: None,
        }
    );

    // Unpacking with `green` as fallback unpacks `green`'s pack, keeps `src/kept.rs` at the
    // pack's recorded time, and touches `src/changed.rs` (which differs from `green`).
    let outcome = unpack(&Pack {
        url: &url,
        checkout: &clone,
        dirs: &dirs,
        rustc: RUSTC,
        cargo_home: &cargo_home,
        home: &home,
        built: None,
        required: &required,
        free: &free,
        fallback: Some(&green),
    })
    .unwrap();
    let Outcome::Unpacked {
        commit,
        behind,
        shortfall,
        ..
    } = outcome
    else {
        panic!("expected fallback unpack to succeed: {outcome:?}");
    };
    assert_eq!(commit, green);
    assert_eq!(behind, 0);
    assert!(shortfall.is_none());
    assert!(clone.join("engine/target/debug/libkept.rlib").is_file());
    assert_eq!(modified(&clone.join("src/kept.rs")), recorded());
    assert!(modified(&clone.join("src/changed.rs")) > recorded());
}

#[test]
fn stale_saved_branch_missing_pack_falls_back_to_green() {
    let (mirror, clone, cargo_home, home, _old_base, green) =
        stale_saved_branch_fixture("fallback-missing", false);
    let url = format!("file://{}", mirror.display());
    let dirs = ["engine/target".to_owned(), "ignite/target".to_owned()];
    let required = ["engine/crates/**".to_owned()];
    let free = |_: &Path| Some(20 * GB);

    // Without fallback, HEAD has no pack on the mirror.
    let without_fallback = super::super::outside::probe(&Pack {
        url: &url,
        checkout: &clone,
        dirs: &dirs,
        rustc: RUSTC,
        cargo_home: &cargo_home,
        home: &home,
        built: None,
        required: &required,
        free: &free,
        fallback: None,
    })
    .unwrap();
    assert!(
        matches!(without_fallback, PackProbe::Unusable(ref reason) if reason.contains("no pack of")),
        "{without_fallback:?}"
    );

    // With `green` as fallback, both probe and unpack use `green`'s pack.
    let probed = super::super::outside::probe(&Pack {
        url: &url,
        checkout: &clone,
        dirs: &dirs,
        rustc: RUSTC,
        cargo_home: &cargo_home,
        home: &home,
        built: None,
        required: &required,
        free: &free,
        fallback: Some(&green),
    })
    .unwrap();
    assert_eq!(
        probed,
        PackProbe::Fits {
            commit: green.clone(),
            behind: 0,
            shortfall: None,
        }
    );

    let unpacked = unpack(&Pack {
        url: &url,
        checkout: &clone,
        dirs: &dirs,
        rustc: RUSTC,
        cargo_home: &cargo_home,
        home: &home,
        built: None,
        required: &required,
        free: &free,
        fallback: Some(&green),
    })
    .unwrap();
    assert!(
        matches!(unpacked, Outcome::Unpacked { ref commit, behind: 0, .. } if commit == &green),
        "{unpacked:?}"
    );
}

#[test]
fn probe_and_unpack_find_the_compatible_pack_across_a_commit_burst() {
    use std::cell::RefCell;

    use super::super::lookup::RECENT;
    use super::super::outside::{probe_with, unpack_with};

    let f = Fixture::new("commit-burst", true, RUSTC);
    let dir = f.mirror.parent().unwrap();
    let checkout = f.clone_with_user();
    git(&checkout, &["checkout", "-qb", "side"]);
    let side = empty_commit(&checkout, "side");
    make_pack(&checkout, dir, &f.mirror, &side, RUSTC);
    git(&checkout, &["checkout", "-q", "main"]);
    let incompatible = empty_commit(&checkout, "incompatible pack");
    make_pack(&checkout, dir, &f.mirror, &incompatible, "another rustc");
    let expired = empty_commit(&checkout, "expired pack");
    for step in 4..38 {
        empty_commit(&checkout, &format!("burst {step}"));
    }
    git(
        &checkout,
        &["merge", "-q", "--no-ff", "-m", "merge side", "side"],
    );

    let url = format!("file://{}", f.mirror.display());
    let dirs = DIRS.map(str::to_owned);
    let required = REQUIRED.map(str::to_owned);
    let pack = Pack {
        url: &url,
        checkout: &checkout,
        dirs: &dirs,
        rustc: RUSTC,
        cargo_home: &f.cargo_home,
        home: &f.home,
        built: None,
        required: &required,
        free: &|_| None,
        fallback: None,
    };
    let reads = RefCell::new(Vec::new());
    let fetch = |address: &str| {
        let object = address.strip_prefix(&format!("{url}/")).unwrap();
        reads.borrow_mut().push(object.to_owned());
        fs::read_to_string(f.mirror.join(object)).ok()
    };
    let index_of = |commit: &Commit| format!("{}.parts", name(commit));
    let before = refs::first_parents(&checkout, &refs::head(&checkout).unwrap(), 39)
        .unwrap()
        .into_iter()
        .find(|commit| {
            let index = fetch(&format!("{url}/{}", index_of(commit)));
            index.is_some() && *commit != incompatible
        });
    assert_eq!(before.as_ref(), Some(&f.packed));
    assert_eq!(reads.take().len(), 39);

    let own = f.own_build();
    // The pack exists in the mirror, but the old nearby lookup cannot reach it without the index.
    let missing = probe_with(&pack, &fetch).unwrap();
    assert!(matches!(missing, PackProbe::Unusable(_)), "{missing:?}");
    assert_eq!(reads.take().len(), 32);
    assert!(own.exists());

    // Publication order differs from first-parent order. The merged side commit is reachable
    // through a second parent only, and the expired entry's individual index is gone.
    write(
        &f.mirror.join(RECENT),
        &format!("{side}\n{}\n{incompatible}\n{expired}\n", f.packed),
    );
    let check_reads = || {
        let reads = reads.take();
        assert_eq!(reads.len(), 35);
        assert_eq!(
            reads[31..],
            [
                RECENT.to_owned(),
                index_of(&expired),
                index_of(&incompatible),
                index_of(&f.packed)
            ]
        );
    };

    assert_eq!(
        probe_with(&pack, &fetch).unwrap(),
        PackProbe::Fits {
            commit: f.packed.clone(),
            behind: 38,
            shortfall: None,
        }
    );
    check_reads();
    assert!(own.exists());

    let outcome = unpack_with(&pack, &fetch).unwrap();
    assert!(
        matches!(outcome, Outcome::Unpacked { ref commit, behind: 38, .. } if commit == &f.packed),
        "{outcome:?}"
    );
    check_reads();
    assert!(!own.exists());
    assert_eq!(modified(&checkout.join("src/kept.rs")), recorded());
    assert!(modified(&checkout.join("src/changed.rs")) > recorded());
}
