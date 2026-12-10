//! Each platform's replacement in a temporary folder, and the rules that refuse one.

use std::cell::RefCell;

use super::*;

const SEED_SERIAL: u64 = 20;
const MAJOR: u32 = 2;

/// A temporary install: an update folder and a host of `kind` whose seed names
/// [`SEED_SERIAL`].
struct Install {
    _dir: tempfile::TempDir,
    layout: Layout,
    host: RunningHost,
}

fn seed_manifest(serial: u64) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "format": 1, "serial": serial, "sha": "1111111111111111111111111111111111111111",
        "built_at": "2026-12-02T10:00:00Z", "platform": "linux-x64", "interface": [2, 7],
        "save_format": 16, "files": [],
    }))
    .unwrap()
}

/// The running executable's path inside an install of `kind` under `apps`.
fn exe_path(apps: &Path, kind: Kind) -> PathBuf {
    match kind {
        Kind::MacBundle => apps.join("Vellum.app/Contents/MacOS/vellum_desktop"),
        Kind::WindowsExe => apps.join("Vellum.exe"),
        Kind::LinuxExe => apps.join("vellum_desktop"),
    }
}

fn install_at(kind: Kind, apps: &str) -> Install {
    let dir = tempfile::tempdir().unwrap();
    let apps = dir.path().join(apps);
    let exe = exe_path(&apps, kind);
    fs::create_dir_all(exe.parent().unwrap()).unwrap();
    fs::write(&exe, b"old host").unwrap();
    let seed = match kind {
        Kind::MacBundle => apps.join("Vellum.app/Contents/Resources/seed"),
        Kind::WindowsExe | Kind::LinuxExe => apps.join("seed"),
    };
    fs::create_dir_all(&seed).unwrap();
    fs::write(seed.join(MANIFEST), seed_manifest(SEED_SERIAL)).unwrap();
    let layout = Layout::new(&dir.path().join("data"));
    fs::create_dir_all(layout.store()).unwrap();
    let host = RunningHost::locate(&exe, kind).unwrap();
    Install {
        _dir: dir,
        layout,
        host,
    }
}

fn install(kind: Kind) -> Install {
    install_at(kind, "Applications")
}

fn release(serial: u64) -> HostRelease {
    HostRelease {
        serial,
        commit: "2222222222222222222222222222222222222222".to_owned(),
        interface: [MAJOR, 7],
    }
}

/// The manifest entries of the published host of `kind`, with their contents put in the store.
fn published(install: &Install, files: &[(&str, &[u8])]) -> Vec<File> {
    files
        .iter()
        .map(|&(path, contents)| {
            let sha256 = crate::verify::hash_bytes(contents);
            fs::write(install.layout.stored(&sha256), contents).unwrap();
            File {
                path: path.to_owned(),
                sha256,
                size: contents.len() as u64,
                group: GROUP.to_owned(),
            }
        })
        .collect()
}

const BUNDLE: &[(&str, &[u8])] = &[
    ("host/Vellum.app/Contents/MacOS/vellum_desktop", b"new host"),
    ("host/Vellum.app/Contents/Info.plist", b"plist"),
    (
        "host/Vellum.app/Contents/Resources/seed/manifest.json",
        b"{}",
    ),
];

/// Stands in for the next launch: a different process, which reads the marker another wrote.
fn next_launch(layout: &Layout) {
    let mut marker = read_marker(layout).unwrap();
    marker.pid = marker.pid.wrapping_add(1);
    fs::write(
        layout.root().join(MARKER),
        serde_json::to_vec(&marker).unwrap(),
    )
    .unwrap();
}

fn checked(install: &Install, release: &HostRelease) -> Result<(), Refusal> {
    let serial = install.host.serial(&install.layout);
    install.host.check(release, MAJOR, serial)
}

#[test]
fn finds_the_host_and_its_seed_serial_but_not_a_development_build() {
    let mac = install(Kind::MacBundle);
    assert!(mac.host.path.ends_with("Vellum.app"));
    assert_eq!(mac.host.seed_serial, SEED_SERIAL);
    let linux = install(Kind::LinuxExe);
    assert_eq!(linux.host.path, linux.host.exe);

    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("target/debug/vellum_desktop");
    fs::create_dir_all(exe.parent().unwrap()).unwrap();
    fs::write(&exe, b"dev").unwrap();
    assert_eq!(RunningHost::locate(&exe, Kind::LinuxExe), None);
    assert_eq!(RunningHost::locate(&exe, Kind::MacBundle), None);
}

#[test]
fn only_a_higher_serial_of_the_same_major_replaces_the_host() {
    let install = install(Kind::LinuxExe);
    assert_eq!(checked(&install, &release(SEED_SERIAL + 1)), Ok(()));
    assert_eq!(
        checked(&install, &release(SEED_SERIAL)),
        Err(Refusal::NotNewer)
    );
    assert_eq!(
        checked(&install, &release(SEED_SERIAL - 1)),
        Err(Refusal::NotNewer)
    );
    let mut other = release(SEED_SERIAL + 1);
    other.interface = [MAJOR + 1, 0];
    assert_eq!(checked(&install, &other), Err(Refusal::OtherMajor));
}

#[test]
fn a_translocated_bundle_is_never_replaced() {
    let install = install_at(Kind::MacBundle, "AppTranslocation/0A1B2C/d");
    assert_eq!(
        checked(&install, &release(SEED_SERIAL + 1)),
        Err(Refusal::Translocated)
    );
}

#[cfg(unix)]
#[test]
fn a_host_in_a_folder_the_player_cannot_write_is_never_replaced() {
    use std::os::unix::fs::PermissionsExt;
    let install = install(Kind::LinuxExe);
    let parent = install.host.parent().to_path_buf();
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o555)).unwrap();
    let writable = confined::create_temp_file(&parent, "root").map(|(path, _)| path);
    let result = checked(&install, &release(SEED_SERIAL + 1));
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o755)).unwrap();
    // A superuser can write anywhere, and then the rule has nothing to refuse.
    if let Ok(path) = writable {
        fs::remove_file(path).unwrap();
        return;
    }
    assert!(matches!(result, Err(Refusal::NotWritable(_))), "{result:?}");
    assert_eq!(fs::read(&install.host.exe).unwrap(), b"old host");
}

#[test]
fn host_files_must_make_one_host_of_the_platform_kind() {
    let install = install(Kind::LinuxExe);
    let file = |path: &str| File {
        path: path.to_owned(),
        sha256: "00".repeat(32),
        size: 1,
        group: GROUP.to_owned(),
    };
    let plan = |files: &[File]| install.host.plan(files).map(|planned| planned.len());
    assert_eq!(plan(&[file("host/vellum_desktop")]), Ok(1));
    for bad in [
        vec![],
        vec![file("vellum_desktop")],
        vec![file("host/vellum_desktop"), file("host/other")],
        vec![file("host/dir/vellum_desktop")],
    ] {
        assert!(matches!(plan(&bad), Err(Refusal::Malformed(_))), "{bad:?}");
    }
    let mac = self::install(Kind::MacBundle);
    let mixed = [
        file("host/Vellum.app/Contents/Info.plist"),
        file("host/Other.app/Contents/Info.plist"),
    ];
    assert!(matches!(mac.host.plan(&mixed), Err(Refusal::Malformed(_))));
}

#[test]
fn macos_assembles_and_checks_the_new_bundle_then_swaps_it_in() {
    let install = install(Kind::MacBundle);
    let files = published(&install, BUNDLE);
    let planned = install.host.plan(&files).unwrap();
    let checked_paths = RefCell::new(Vec::new());
    let codesign = |bundle: &Path| {
        checked_paths.borrow_mut().push(bundle.to_path_buf());
        assert_eq!(
            fs::read(bundle.join("Contents/MacOS/vellum_desktop")).unwrap(),
            b"new host"
        );
        Ok(())
    };
    let release = release(SEED_SERIAL + 1);
    install
        .host
        .install(&install.layout, &release, &planned, &codesign)
        .unwrap();

    let parent = install.host.parent();
    assert_eq!(*checked_paths.borrow(), [parent.join("Vellum.app.new")]);
    assert_eq!(fs::read(&install.host.exe).unwrap(), b"new host");
    assert_eq!(
        fs::read(install.host.path.join("Contents/Info.plist")).unwrap(),
        b"plist"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&install.host.exe), 0o755);
        assert_eq!(mode(&install.host.path.join("Contents/Info.plist")), 0o644);
    }
    let old = parent.join("Vellum.app.old");
    assert_eq!(
        fs::read(old.join("Contents/MacOS/vellum_desktop")).unwrap(),
        b"old host"
    );
    // The process that installed keeps the bundle it runs from.
    install.host.remove_leftovers(&install.layout);
    assert!(old.exists());
    assert_eq!(checked(&install, &release), Err(Refusal::NotNewer));

    next_launch(&install.layout);
    install.host.remove_leftovers(&install.layout);
    assert!(!old.exists());
    assert!(!parent.join("Vellum.app.new").exists());
}

#[test]
fn windows_moves_the_running_executable_aside_and_deletes_it_at_the_next_start() {
    let install = install(Kind::WindowsExe);
    let files = published(&install, &[("host/Vellum.exe", b"new host")]);
    let planned = install.host.plan(&files).unwrap();
    let release = release(SEED_SERIAL + 1);
    install
        .host
        .install(&install.layout, &release, &planned, &|_: &Path| Ok(()))
        .unwrap();

    let old = install.host.parent().join("Vellum.exe.old");
    assert_eq!(fs::read(&install.host.exe).unwrap(), b"new host");
    assert_eq!(fs::read(&old).unwrap(), b"old host");
    assert!(!install.host.parent().join("Vellum.exe.new").exists());

    next_launch(&install.layout);
    // The seed still names the old serial; the marker says this executable is the new host.
    assert_eq!(install.host.serial(&install.layout), SEED_SERIAL + 1);
    install.host.remove_leftovers(&install.layout);
    assert!(!old.exists());
    assert_eq!(fs::read(&install.host.exe).unwrap(), b"new host");
}

#[test]
fn linux_renames_a_flushed_executable_over_the_host() {
    let install = install(Kind::LinuxExe);
    let files = published(&install, &[("host/vellum_desktop", b"new host")]);
    let planned = install.host.plan(&files).unwrap();
    install
        .host
        .install(
            &install.layout,
            &release(SEED_SERIAL + 1),
            &planned,
            &|_: &Path| Ok(()),
        )
        .unwrap();

    assert_eq!(fs::read(&install.host.exe).unwrap(), b"new host");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&install.host.exe)
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o755);
    }
    let names: Vec<_> = fs::read_dir(install.host.parent())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");

    // An older installer put back by hand counts as its seed's serial again.
    next_launch(&install.layout);
    fs::write(&install.host.exe, b"old host").unwrap();
    assert_eq!(install.host.serial(&install.layout), SEED_SERIAL);
}

#[test]
fn a_bundle_codesign_rejects_leaves_the_running_host_alone() {
    let install = install(Kind::MacBundle);
    let files = published(&install, BUNDLE);
    let planned = install.host.plan(&files).unwrap();
    let rejected = |_: &Path| Err(io::Error::other("not signed"));
    let result = install.host.install(
        &install.layout,
        &release(SEED_SERIAL + 1),
        &planned,
        &rejected,
    );

    assert!(result.is_err());
    assert_eq!(fs::read(&install.host.exe).unwrap(), b"old host");
    assert!(!install.host.parent().join("Vellum.app.new").exists());
    assert!(!install.host.parent().join("Vellum.app.old").exists());
    assert_eq!(install.host.serial(&install.layout), SEED_SERIAL);
}

#[test]
fn a_stored_file_that_changed_since_its_download_installs_nothing() {
    for kind in [Kind::WindowsExe, Kind::LinuxExe] {
        let install = install(kind);
        let name = install.host.exe.file_name().unwrap().to_str().unwrap();
        let files = published(&install, &[(&format!("host/{name}"), b"new host")]);
        fs::write(install.layout.stored(&files[0].sha256), b"new hosT").unwrap();
        let planned = install.host.plan(&files).unwrap();
        let result = install.host.install(
            &install.layout,
            &release(SEED_SERIAL + 1),
            &planned,
            &|_: &Path| Ok(()),
        );

        assert!(result.is_err(), "{kind:?}");
        assert_eq!(fs::read(&install.host.exe).unwrap(), b"old host");
        let names = fs::read_dir(install.host.parent()).unwrap().count();
        assert_eq!(names, 2, "{kind:?}: only the host and its seed");
    }
}
