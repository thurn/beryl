use std::path::Path;
use std::process::Command;

use vellum_update::manifest::parse;
use vellum_update::{Current, Layout, Version};

use crate::client::{Client, Libraries, Start, library_commit};
use crate::ffi::{Api, INTERFACE_MAJOR, VELLUM_WAKE_NEVER};
use crate::library::{LIBRARY, SeedAnchor, Source, ValidatedLibrary, Validator, seed_anchor};
use crate::support::{self, SignedSpec};
use crate::swap::{Kind, Swapper, Version as SwapVersion};
use crate::wake::WakeCell;

const ABORT_CHILD_ENV: &str = "VELLUM_STUB_ABORT_CHILD";

fn test_wake() -> &'static WakeCell {
    WakeCell::leak(|| {})
}

fn explicit(path: &Path) -> ValidatedLibrary {
    ValidatedLibrary::for_test_path(path.to_path_buf(), None)
}

#[test]
fn ok_stub_loads_and_runs_frames() {
    let scratch = support::Scratch::new("ok");
    let api = Api::load(&explicit(support::stub_ok())).expect("load ok stub");
    assert_eq!(
        library_commit(&api).as_deref(),
        Some("0000000000000000000000000000000000000000")
    );
    let mut client = Client::start(
        &api,
        &Start {
            data_dir: scratch.path(),
            version_dir: None,
            fixture: None,
            display_hz: 60.0,
            wake: test_wake(),
            handoff: None,
            channel: None,
        },
    )
    .expect("start ok stub");
    client.offscreen(800, 600).expect("attach offscreen");
    let (wake, _) = client.frame(0, true);
    assert_eq!(wake.kind, VELLUM_WAKE_NEVER);
    assert!(client.next_request().is_none());
    assert!(!client.failed());
    client.close();
}

#[test]
fn bad_major_stub_is_refused() {
    let Err(error) = Api::load(&explicit(support::stub_bad_major())) else {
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
    let api = Api::load(&explicit(support::stub_null_start())).expect("load null_start stub");
    let result = Client::start(
        &api,
        &Start {
            data_dir: scratch.path(),
            version_dir: None,
            fixture: None,
            display_hz: 60.0,
            wake: test_wake(),
            handoff: None,
            channel: None,
        },
    );
    assert!(result.is_err(), "null_start stub should return NULL");
}

/// A seed folder with no card store makes the library return NULL from `vellum_client_new`. The
/// host must return that as an error, which `main` shows as a dialog, instead of aborting.
#[test]
fn a_missing_card_store_is_reported_as_a_damaged_installation() {
    let scratch = support::Scratch::new("missing-card-store");
    let api = Api::load(&explicit(support::stub_missing_card_store())).expect("load the stub");
    let Err(error) = Client::start(
        &api,
        &Start {
            data_dir: scratch.path(),
            version_dir: None,
            fixture: None,
            display_hz: 60.0,
            wake: test_wake(),
            handoff: None,
            channel: None,
        },
    ) else {
        panic!("the stub returns NULL, so the start fails");
    };
    assert!(
        error.contains("card-store.tsv"),
        "the library's error: {error}"
    );
    assert_eq!(
        crate::dialog::friendly(&error),
        "Vellum's installation is damaged. Reinstall Vellum."
    );
}

#[test]
fn abort_frame_stub_aborts_child_process() {
    if std::env::var_os(ABORT_CHILD_ENV).is_some() {
        let scratch = support::Scratch::new("abort-child");
        let api = Api::load(&explicit(support::stub_abort_frame())).expect("load abort_frame stub");
        let mut client = Client::start(
            &api,
            &Start {
                data_dir: scratch.path(),
                version_dir: None,
                fixture: None,
                display_hz: 60.0,
                wake: test_wake(),
                handoff: None,
                channel: None,
            },
        )
        .expect("start abort_frame stub");
        client.offscreen(800, 600).expect("attach offscreen");
        let _ = client.frame(0, false);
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
    let signer = support::TestSigner::new(11);
    let validator = Validator::with_keys(layout.clone(), signer.keys());

    let good_dir = support::install_signed_version(
        scratch.path(),
        &SignedSpec {
            dir_sha: support::STUB_COMMIT,
            manifest_sha: support::STUB_COMMIT,
            serial: 2,
            interface_major: INTERFACE_MAJOR,
            platform: support::PLATFORM,
            library: support::stub_ok(),
            extra_base: &[("assets/cards.txt", b"cards")],
        },
        &signer,
    );
    let bad_dir = support::install_signed_version(
        scratch.path(),
        &SignedSpec {
            dir_sha: "2222222bad",
            manifest_sha: "2222222bad",
            serial: 3,
            interface_major: INTERFACE_MAJOR + 1,
            platform: support::PLATFORM,
            library: support::stub_bad_major(),
            extra_base: &[],
        },
        &signer,
    );
    let good_manifest =
        parse(&std::fs::read(layout.manifest(support::STUB_COMMIT)).unwrap()).expect("parse good");
    assert_eq!(good_manifest.serial, 2);
    assert_eq!(good_manifest.interface, [INTERFACE_MAJOR, 1]);
    let bad_manifest =
        parse(&std::fs::read(layout.manifest("2222222bad")).unwrap()).expect("parse bad");
    assert_eq!(bad_manifest.serial, 3);
    assert_eq!(bad_manifest.interface, [INTERFACE_MAJOR + 1, 1]);

    assert_eq!(
        validator.version_status(support::STUB_COMMIT),
        Version::Ready
    );
    let validated = validator
        .validate(&Source::Version(support::STUB_COMMIT.into()))
        .expect("validate signed ok stub");
    assert_eq!(
        validated.version_dir(),
        Some(std::fs::canonicalize(&good_dir).unwrap().as_path())
    );
    assert_eq!(validated.commit(), Some(support::STUB_COMMIT));
    assert_eq!(validated.serial(), Some(2));
    Api::load(&validated).expect("load installed ok stub");

    assert_eq!(bad_dir, layout.version("2222222bad"));
    assert_eq!(
        validator.version_status("2222222bad"),
        Version::Incompatible
    );
    assert!(
        validator
            .validate(&Source::Version("2222222bad".into()))
            .is_err()
    );
}

#[test]
fn downloaded_version_validation_refuses_unsigned_altered_incomplete_or_mismatched() {
    let scratch = support::Scratch::new("refuse");
    let layout = Layout::new(scratch.path());
    let signer = support::TestSigner::new(22);
    let other_signer = support::TestSigner::new(23);
    let validator = Validator::with_keys(layout.clone(), signer.keys());

    let sha = "3333333good";
    support::install_signed_version(
        scratch.path(),
        &SignedSpec {
            dir_sha: sha,
            manifest_sha: sha,
            serial: 5,
            interface_major: INTERFACE_MAJOR,
            platform: support::PLATFORM,
            library: support::stub_ok(),
            extra_base: &[("card-store.tsv", b"cards-v1")],
        },
        &signer,
    );
    assert!(validator.validate(&Source::Version(sha.into())).is_ok());

    // Production validator has no compiled release key yet and must refuse downloaded versions.
    let production = Validator::production(layout.clone());
    assert!(production.validate(&Source::Version(sha.into())).is_err());

    // Wrong key.
    let wrong_key_validator = Validator::with_keys(layout.clone(), other_signer.keys());
    assert!(
        wrong_key_validator
            .validate(&Source::Version(sha.into()))
            .is_err()
    );

    // Altered base file.
    std::fs::write(layout.version(sha).join("card-store.tsv"), b"tampered").unwrap();
    assert!(validator.validate(&Source::Version(sha.into())).is_err());

    // Missing base file.
    std::fs::remove_file(layout.version(sha).join("card-store.tsv")).unwrap();
    assert!(validator.validate(&Source::Version(sha.into())).is_err());

    // Restore base file, then corrupt and remove signature.
    std::fs::write(layout.version(sha).join("card-store.tsv"), b"cards-v1").unwrap();
    std::fs::write(layout.signature(sha), b"corrupt").unwrap();
    assert!(validator.validate(&Source::Version(sha.into())).is_err());
    std::fs::remove_file(layout.signature(sha)).unwrap();
    assert!(validator.validate(&Source::Version(sha.into())).is_err());

    // Mismatched directory commit vs manifest.sha.
    support::install_signed_version(
        scratch.path(),
        &SignedSpec {
            dir_sha: "4444444dir",
            manifest_sha: "5555555manifest",
            serial: 6,
            interface_major: INTERFACE_MAJOR,
            platform: support::PLATFORM,
            library: support::stub_ok(),
            extra_base: &[],
        },
        &signer,
    );
    assert!(
        validator
            .validate(&Source::Version("4444444dir".into()))
            .is_err()
    );

    // Wrong platform.
    let wrong_platform = if cfg!(target_os = "macos") {
        "windows-x64"
    } else {
        "macos-arm64"
    };
    support::install_signed_version(
        scratch.path(),
        &SignedSpec {
            dir_sha: "6666666plat",
            manifest_sha: "6666666plat",
            serial: 7,
            interface_major: INTERFACE_MAJOR,
            platform: wrong_platform,
            library: support::stub_ok(),
            extra_base: &[],
        },
        &signer,
    );
    assert!(
        validator
            .validate(&Source::Version("6666666plat".into()))
            .is_err()
    );
}

#[test]
fn packaged_seed_runs_inside_its_anchor_and_refuses_escape() {
    let scratch = support::Scratch::new("seed");
    let layout = Layout::new(scratch.path());
    let production = Validator::production(layout);

    let exe = if cfg!(target_os = "macos") {
        scratch
            .path()
            .join("Vellum.app")
            .join("Contents")
            .join("MacOS")
            .join("Vellum")
    } else if cfg!(target_os = "linux") {
        scratch.path().join("vellum").join("vellum")
    } else {
        scratch.path().join("Vellum").join("Vellum.exe")
    };
    let anchor: SeedAnchor = seed_anchor(&exe);
    std::fs::create_dir_all(&anchor.library_dir).unwrap();
    std::fs::create_dir_all(&anchor.version_dir).unwrap();
    std::fs::copy(support::stub_ok(), anchor.library_dir.join(LIBRARY)).unwrap();

    let validated = production
        .validate(&Source::Seed(anchor.clone()))
        .expect("valid packaged seed should pass production validation");
    assert_eq!(
        validated.library(),
        std::fs::canonicalize(anchor.library_dir.join(LIBRARY)).unwrap()
    );
    Api::load(&validated).expect("load validated seed");

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let outside = support::Scratch::new("seed-outside");
        let outside_lib = outside.path().join(LIBRARY);
        std::fs::copy(support::stub_ok(), &outside_lib).unwrap();
        let seed_lib = anchor.library_dir.join(LIBRARY);
        std::fs::remove_file(&seed_lib).unwrap();
        symlink(&outside_lib, &seed_lib).unwrap();
        assert!(
            production.validate(&Source::Seed(anchor)).is_err(),
            "symlinked seed library resolving outside its anchor must be refused"
        );
    }
}

#[test]
fn live_swap_and_reload_validate_before_loading_and_fall_back_on_tampered_target() {
    let scratch = support::Scratch::new("live-swap");
    let layout = Layout::new(scratch.path());
    let signer = support::TestSigner::new(33);
    let validator = Validator::with_keys(layout.clone(), signer.keys());

    let old = support::STUB_COMMIT;
    let bad = "2222222bad";
    support::install_signed_version(
        scratch.path(),
        &SignedSpec {
            dir_sha: old,
            manifest_sha: old,
            serial: 10,
            interface_major: INTERFACE_MAJOR,
            platform: support::PLATFORM,
            library: support::stub_ok(),
            extra_base: &[("card-store.tsv", b"cards-old")],
        },
        &signer,
    );
    support::install_signed_version(
        scratch.path(),
        &SignedSpec {
            dir_sha: bad,
            manifest_sha: bad,
            serial: 11,
            interface_major: INTERFACE_MAJOR,
            platform: support::PLATFORM,
            library: support::stub_ok(),
            extra_base: &[("card-store.tsv", b"cards-new")],
        },
        &signer,
    );
    // Tamper with the swap target's base file before swap is requested.
    std::fs::write(layout.version(bad).join("card-store.tsv"), b"corrupted").unwrap();
    Current::new(old.into(), 10, "public".into())
        .write(&layout.current_file())
        .unwrap();

    let validated = validator
        .validate(&Source::Version(old.into()))
        .expect("validate old");
    let api = Api::load(&validated).expect("load old");
    let wake = test_wake();
    let mut client = Client::start(
        &api,
        &Start {
            data_dir: scratch.path(),
            version_dir: validated.version_dir(),
            fixture: None,
            display_hz: 60.0,
            wake,
            handoff: None,
            channel: None,
        },
    )
    .expect("start old");
    client.offscreen(800, 600).expect("attach old");

    let mut swapper = Swapper::new(
        layout.clone(),
        SwapVersion {
            source: Source::Version(old.into()),
            located: validated.located(),
            commit: Some(old.into()),
        },
        None,
    );
    let mut libraries = Libraries {
        validator: &validator,
        data_dir: scratch.path(),
        fixture: None,
        display_hz: 60.0,
        wake,
        channel: None,
        attach: |client: &mut Client| client.offscreen(800, 600),
    };

    // Swapping to the tampered target fails pre-load validation, marks it bad, and falls back
    // to `old` (re-validating `old` as well).
    swapper
        .request(&mut libraries, &mut client, Kind::Swap(bad.into()), 0)
        .expect("swap falls back to valid old version");
    let current = Current::read(&layout.current_file()).unwrap().unwrap();
    assert_eq!(current.current, old);
    assert_eq!(current.pending, None);
    assert!(current.bad.contains(&bad.to_owned()));

    // Reloading `old` succeeds while `old` is intact, and fails if `old` is tampered with.
    swapper
        .request(&mut libraries, &mut client, Kind::Reload, 1)
        .expect("reload intact old version");
    std::fs::write(layout.version(old).join("card-store.tsv"), b"tampered-old").unwrap();
    assert!(
        swapper
            .request(&mut libraries, &mut client, Kind::Reload, 2)
            .is_err(),
        "reload must refuse a version that was altered on disk"
    );
    client.close();
}

/// Installs a signed version `sha` of `library` at `serial` for the build-identity test.
fn install_build(
    scratch: &Path,
    sha: &str,
    serial: u64,
    library: &Path,
    signer: &support::TestSigner,
) {
    support::install_signed_version(
        scratch,
        &SignedSpec {
            dir_sha: sha,
            manifest_sha: sha,
            serial,
            interface_major: INTERFACE_MAJOR,
            platform: support::PLATFORM,
            library,
            extra_base: &[("card-store.tsv", b"cards")],
        },
        signer,
    );
}

/// A packaging error can put one build's library in another version's signed folder, which
/// passes signature and hash verification. The load that startup, swap and fallback share must
/// refuse it, so no client ever starts from it, while libraries that report their manifest's
/// commit start and swap as before.
#[test]
fn a_library_whose_build_info_names_another_commit_never_starts() {
    let scratch = support::Scratch::new("build-identity");
    let layout = Layout::new(scratch.path());
    let signer = support::TestSigner::new(44);
    let validator = Validator::with_keys(layout.clone(), signer.keys());
    let old = support::STUB_COMMIT;
    let new = support::OTHER_BUILD_COMMIT;
    let mismatched = "3333333333333333333333333333333333333333";
    install_build(scratch.path(), old, 10, support::stub_ok(), &signer);
    install_build(
        scratch.path(),
        new,
        11,
        support::stub_other_build(),
        &signer,
    );
    // The library reports `new`'s commit, but the folder and its signed manifest name another.
    install_build(
        scratch.path(),
        mismatched,
        12,
        support::stub_other_build(),
        &signer,
    );
    Current::new(old.into(), 10, "public".into())
        .write(&layout.current_file())
        .unwrap();

    // Startup: pre-load verification passes, and the load refuses the library.
    let refused = validator
        .validate(&Source::Version(mismatched.into()))
        .expect("the mismatched version's files verify");
    let Err(error) = Api::load(&refused) else {
        panic!("a library reporting another commit was loaded");
    };
    assert!(error.contains("manifest names"), "{error}");

    // Startup with a matching build.
    let validated = validator
        .validate(&Source::Version(old.into()))
        .expect("validate old");
    let api = Api::load(&validated).expect("load old");
    let wake = test_wake();
    let mut client = Client::start(
        &api,
        &Start {
            data_dir: scratch.path(),
            version_dir: validated.version_dir(),
            fixture: None,
            display_hz: 60.0,
            wake,
            handoff: None,
            channel: None,
        },
    )
    .expect("start old");
    client.offscreen(800, 600).expect("attach old");

    let started = std::cell::RefCell::new(Vec::new());
    let running = Client::commit;
    let mut swapper = Swapper::new(
        layout.clone(),
        SwapVersion {
            source: Source::Version(old.into()),
            located: validated.located(),
            commit: Some(old.into()),
        },
        None,
    );
    let mut libraries = Libraries {
        validator: &validator,
        data_dir: scratch.path(),
        fixture: None,
        display_hz: 60.0,
        wake,
        channel: None,
        attach: |client: &mut Client| {
            started.borrow_mut().push(running(client));
            client.offscreen(800, 600)
        },
    };

    // A swap to the mismatched version marks it bad and returns to the previous build. The only
    // client given the target is the old build's again.
    swapper
        .request(
            &mut libraries,
            &mut client,
            Kind::Swap(mismatched.into()),
            0,
        )
        .expect("the swap falls back to the old build");
    let current = Current::read(&layout.current_file()).unwrap().unwrap();
    assert_eq!(current.current, old);
    assert_eq!(current.pending, None);
    assert!(current.bad.contains(&mismatched.to_owned()), "{current:?}");
    assert_eq!(*started.borrow(), [Some(old.to_owned())]);
    assert_eq!(running(&client).as_deref(), Some(old));

    // A swap to a matching build runs it.
    swapper
        .request(&mut libraries, &mut client, Kind::Swap(new.into()), 1)
        .expect("swap to the matching build");
    assert_eq!(running(&client).as_deref(), Some(new));
    let current = Current::read(&layout.current_file()).unwrap().unwrap();
    assert_eq!(current.pending.as_deref(), Some(new));
    assert_eq!(
        *started.borrow(),
        [Some(old.to_owned()), Some(new.to_owned())]
    );
    client.close();
}

/// Calls the stub's counter `name`.
#[allow(unsafe_code)]
fn stub_count(library: &Path, name: &str) -> u32 {
    // SAFETY: the stub exports `name` as `uint32_t name(void)`, and loading a library that is
    // already loaded returns the same instance, with the counters the host's calls changed.
    unsafe {
        let library = libloading::Library::new(library).expect("load the stub");
        let read = library
            .get::<unsafe extern "C" fn() -> u32>(name.as_bytes())
            .expect("the stub exports its counters");
        read()
    }
}

/// With a library that exports `vellum_client_key_code`, a semicolon reaches it as HID usage
/// 0x33 and `vellum_client_key` is not called, for a press and for the release that focus loss
/// sends. With one that does not, the key goes through `vellum_client_key` as before.
#[test]
fn keys_go_through_the_key_code_function_when_the_library_has_it() {
    use winit::dpi::PhysicalSize;
    use winit::event::ElementState;
    use winit::keyboard::{KeyCode, PhysicalKey};

    use crate::events::{Event, Translator};
    use crate::ffi::{VELLUM_KEY_DOWN, VELLUM_KEY_UP};
    use crate::focus::Focus;

    let start = |path: &'static Path| {
        let scratch = support::Scratch::new("key-code");
        let api = Api::load(&explicit(path)).expect("load stub");
        let client = Client::start(
            &api,
            &Start {
                data_dir: scratch.path(),
                version_dir: None,
                fixture: None,
                display_hz: 60.0,
                wake: test_wake(),
                handoff: None,
                channel: None,
            },
        )
        .expect("start stub");
        (client, scratch)
    };
    let translator = Translator::new(PhysicalSize::new(800, 600), 1.0);
    let semicolon = PhysicalKey::Code(KeyCode::Semicolon);

    let path = support::stub_key_code();
    let (mut client, _scratch) = start(path);
    let mut focus = Focus::new(true);
    let event = client
        .key_event(&translator, semicolon, ElementState::Pressed, false)
        .expect("semicolon is a key");
    let Event::KeyCode(key) = event else {
        panic!("a library with vellum_client_key_code is sent key codes, got {event:?}");
    };
    focus.note_key_code(key);
    client.send(event);
    assert_eq!(stub_count(path, "vellum_stub_key_code_calls"), 1);
    assert_eq!(stub_count(path, "vellum_stub_last_usage"), 0x33);
    assert_eq!(stub_count(path, "vellum_stub_last_phase"), VELLUM_KEY_DOWN);
    assert_eq!(stub_count(path, "vellum_stub_key_calls"), 0);

    // Losing focus releases the held key through the same function.
    let change = focus.change(false);
    assert!(change.keys.is_empty());
    for key in change.key_codes {
        client.send(Event::KeyCode(key));
    }
    assert_eq!(stub_count(path, "vellum_stub_key_code_calls"), 2);
    assert_eq!(stub_count(path, "vellum_stub_last_usage"), 0x33);
    assert_eq!(stub_count(path, "vellum_stub_last_phase"), VELLUM_KEY_UP);
    assert_eq!(stub_count(path, "vellum_stub_key_calls"), 0);
    client.close();

    let path = support::stub_ok();
    let (mut client, _scratch) = start(path);
    let before = stub_count(path, "vellum_stub_key_calls");
    let event = client
        .key_event(
            &translator,
            PhysicalKey::Code(KeyCode::KeyA),
            ElementState::Pressed,
            false,
        )
        .expect("A is a key");
    assert!(matches!(event, Event::Key(_)), "got {event:?}");
    client.send(event);
    assert_eq!(stub_count(path, "vellum_stub_key_calls"), before + 1);
    assert_eq!(stub_count(path, "vellum_stub_key_code_calls"), 0);
    client.close();
}
