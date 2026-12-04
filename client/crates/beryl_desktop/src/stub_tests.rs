#[path = "../tests/support.rs"]
mod support;

use std::path::PathBuf;
use std::process::Command;

use beryl_update::manifest::parse;
use beryl_update::{Layout, Version};

use crate::client::{Client, Start, library_commit};
use crate::ffi::{Api, BERYL_WAKE_NEVER, INTERFACE_MAJOR};
use crate::guard::Run;
use crate::library::{Located, locate, version};
use crate::wake::WakeCell;

const ABORT_CHILD_ENV: &str = "BERYL_STUB_ABORT_CHILD";

fn test_wake() -> &'static WakeCell {
    WakeCell::leak(|| {})
}

#[test]
fn ok_stub_loads_and_runs_frames() {
    let scratch = support::Scratch::new("ok");
    let api = Api::load(support::stub_ok()).expect("load ok stub");
    assert_eq!(
        library_commit(&api).as_deref(),
        Some("0000000000000000000000000000000000000000")
    );
    let mut client = Client::start(
        api,
        &Start {
            data_dir: scratch.path(),
            version_dir: None,
            fixture: None,
            display_hz: 60.0,
            wake: test_wake(),
            handoff: None,
        },
    )
    .expect("start ok stub");
    client.offscreen(800, 600).expect("attach offscreen");
    let wake = client.frame(0);
    assert_eq!(wake.kind, BERYL_WAKE_NEVER);
    assert!(client.next_request().is_none());
    assert!(!client.failed());
    client.close();
}

#[test]
fn bad_major_stub_is_refused() {
    let Err(error) = Api::load(support::stub_bad_major()) else {
        panic!("bad major stub should be refused");
    };
    assert!(
        error.contains("interface"),
        "expected interface version error, got {error}"
    );
}

#[test]
fn null_start_stub_fails_to_start() {
    let scratch = support::Scratch::new("null-start");
    let api = Api::load(support::stub_null_start()).expect("load null_start stub");
    let result = Client::start(
        api,
        &Start {
            data_dir: scratch.path(),
            version_dir: None,
            fixture: None,
            display_hz: 60.0,
            wake: test_wake(),
            handoff: None,
        },
    );
    assert!(result.is_err(), "null_start stub should return NULL");
}

#[test]
fn abort_frame_stub_aborts_child_process() {
    if std::env::var_os(ABORT_CHILD_ENV).is_some() {
        let scratch = support::Scratch::new("abort-child");
        let api = Api::load(support::stub_abort_frame()).expect("load abort_frame stub");
        let mut client = Client::start(
            api,
            &Start {
                data_dir: scratch.path(),
                version_dir: None,
                fixture: None,
                display_hz: 60.0,
                wake: test_wake(),
                handoff: None,
            },
        )
        .expect("start abort_frame stub");
        client.offscreen(800, 600).expect("attach offscreen");
        let _ = client.frame(0);
        unreachable!("abort_frame stub did not abort");
    }

    let exe = std::env::current_exe().expect("current test executable");
    let output = Command::new(exe)
        .args([
            "--exact",
            "stub_tests::abort_frame_stub_aborts_child_process",
        ])
        .env(ABORT_CHILD_ENV, "1")
        .output()
        .expect("spawn abort child process");
    assert!(
        !output.status.success(),
        "expected child process to abort, got {:?}",
        output.status
    );
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt as _;
        assert!(
            output.status.signal().is_some(),
            "expected child process to die by signal, got {:?}",
            output.status
        );
    }
}

#[test]
fn install_version_helper_writes_selectable_version_and_refuses_bad_major() {
    let scratch = support::Scratch::new("install");
    let layout = Layout::new(scratch.path());
    let good_dir = support::install_version(
        scratch.path(),
        "1111111good",
        2,
        INTERFACE_MAJOR,
        support::stub_ok(),
    );
    let bad_dir = support::install_version(
        scratch.path(),
        "2222222bad",
        3,
        INTERFACE_MAJOR + 1,
        support::stub_bad_major(),
    );
    let good_manifest =
        parse(&std::fs::read(layout.manifest("1111111good")).unwrap()).expect("parse good");
    assert_eq!(good_manifest.serial, 2);
    assert_eq!(good_manifest.interface, [INTERFACE_MAJOR, 1]);
    let bad_manifest =
        parse(&std::fs::read(layout.manifest("2222222bad")).unwrap()).expect("parse bad");
    assert_eq!(bad_manifest.serial, 3);
    assert_eq!(bad_manifest.interface, [INTERFACE_MAJOR + 1, 1]);

    let seed = Located {
        library: PathBuf::from("seed-library"),
        version_dir: None,
    };

    assert_eq!(version(&layout, "1111111good"), Version::Ready);
    let located = locate(
        scratch.path(),
        &Run::Version("1111111good".into()),
        seed.clone(),
    );
    assert_eq!(located.version_dir.as_deref(), Some(good_dir.as_path()));
    Api::load(&located.library).expect("load installed ok stub");

    assert_eq!(bad_dir, layout.version("2222222bad"));
    assert_eq!(version(&layout, "2222222bad"), Version::Incompatible);
    assert_eq!(locate(scratch.path(), &Run::Seed, seed.clone()), seed);
}
