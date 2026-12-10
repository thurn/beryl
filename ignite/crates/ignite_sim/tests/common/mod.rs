//! Helpers shared by the integration tests.
// Each test binary includes this module and uses only some of it.
#![allow(dead_code)]

use std::path::PathBuf;

use ignite_core::test_files;

/// A fresh path for `name` in this test process's scratch folder.
pub fn temp_path(name: &str) -> PathBuf {
    let path = test_files::temp_dir().join(name);
    let _ = std::fs::remove_file(&path);
    path
}

const BASELINE: &str = "ignite/sim/baseline.toml";

/// The baseline scenario. Reading it here records the read, so the tests' input hash covers
/// the file.
pub fn baseline() -> PathBuf {
    test_files::read(BASELINE).expect("the baseline scenario exists");
    test_files::root()
        .expect("the checkout's root")
        .join(BASELINE)
}
