//! The pack's `root` placed as a symlink to the checkout, so that paths compiled into the
//! pack's binaries resolve here.

use super::*;

/// The donor's checkout, which the fixture's pack names as its `root`.
fn donor(f: &Fixture) -> PathBuf {
    f.clone.with_file_name("donor")
}

#[cfg(unix)]
#[test]
fn a_missing_root_becomes_a_symlink_to_the_checkout() {
    let f = Fixture::new("root-missing", true, RUSTC);
    let root = donor(&f);
    fs::remove_dir_all(&root).unwrap();
    let outcome = f.unpack(None).unwrap();
    assert!(matches!(outcome, Outcome::Unpacked { .. }), "{outcome:?}");
    assert_eq!(
        fs::read_link(&root).unwrap(),
        ignite_os::paths::canonicalize(&f.clone).unwrap()
    );
    assert_eq!(
        fs::read_to_string(root.join("src/kept.rs")).unwrap(),
        "kept",
        "a path under the pack's root reads this checkout's file"
    );
    assert_eq!(
        fs::read_to_string(root_file(&f.clone)).unwrap(),
        format!("{}\n", root.display())
    );
    let data = fs::read(
        f.clone
            .join("engine/target/debug/.fingerprint/kept-0123/dep-lib-kept"),
    )
    .unwrap();
    let kept = format!("{}/src/kept.rs", f.clone.display());
    let registry = format!(
        "{}/registry/src/serde-1.0/lib.rs",
        f.donor_cargo_home.display()
    );
    assert_eq!(
        data,
        dep_info(&[&kept, &registry]),
        "dependency files still name this checkout"
    );
}

#[cfg(unix)]
#[test]
fn a_stale_root_symlink_is_pointed_at_the_checkout() {
    let f = Fixture::new("root-stale", true, RUSTC);
    let root = donor(&f);
    fs::remove_dir_all(&root).unwrap();
    let elsewhere = f.clone.with_file_name("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &root).unwrap();
    f.unpack(None).unwrap();
    assert_eq!(
        fs::read_link(&root).unwrap(),
        ignite_os::paths::canonicalize(&f.clone).unwrap()
    );
}

#[test]
fn a_root_that_is_a_real_directory_is_left_alone() {
    let f = Fixture::new("root-real", true, RUSTC);
    let root = donor(&f);
    let outcome = f.unpack(None).unwrap();
    assert!(matches!(outcome, Outcome::Unpacked { .. }), "{outcome:?}");
    let meta = fs::symlink_metadata(&root).unwrap();
    assert!(meta.is_dir() && !meta.file_type().is_symlink());
    assert!(
        root.join(".git").is_dir(),
        "the donor's own checkout is kept"
    );
    assert!(!root_file(&f.clone).exists());
}
