//! The updater downloads a newer installed host after a poll and installs it when the app says
//! the moment is safe; a failed install leaves the host alone and is counted for the app to
//! report.

use super::*;
use crate::host_replace::{Kind, RunningHost};

const SEED_SERIAL: u64 = 20;

/// A host of `kind` in `dir` whose seed names [`SEED_SERIAL`], with `exe` its executable's path
/// relative to `dir`.
fn running_host(dir: &Path, kind: Kind, exe: &str, seed: &str) -> RunningHost {
    let exe = dir.join(exe);
    fs::create_dir_all(exe.parent().unwrap()).unwrap();
    fs::write(&exe, b"old host").unwrap();
    let seed = dir.join(seed);
    fs::create_dir_all(&seed).unwrap();
    fs::write(
        seed.join(MANIFEST),
        grouped_manifest(RUNNING, SEED_SERIAL, &[]),
    )
    .unwrap();
    RunningHost::locate(&exe, kind).unwrap()
}

/// Version [`SHA`]'s manifest, which offers the host of installer `serial` made of `files`.
fn offering(serial: u64, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut listed = vec![("libvellum.dylib", b"library".as_slice(), "base")];
    listed.extend(
        files
            .iter()
            .map(|&(path, contents)| (path, contents, "host")),
    );
    let mut value: serde_json::Value =
        serde_json::from_slice(&grouped_manifest(SHA, 11, &listed)).unwrap();
    value["host"] = serde_json::json!({"serial": serial, "commit": SHA, "interface": [1, 7]});
    serde_json::to_vec(&value).unwrap()
}

fn rejects(_: &Path) -> io::Result<()> {
    Err(io::Error::other("not signed"))
}

fn signals(poller: &Poller) -> Signals {
    Signals(Arc::clone(&poller.shared))
}

#[test]
fn a_newer_host_downloads_after_the_poll_and_installs_at_the_safe_moment() {
    let dir = tempfile::tempdir().unwrap();
    let host = running_host(dir.path(), Kind::LinuxExe, "app/vellum_desktop", "app/seed");
    let stub = Stub::default();
    stub.manifest(&offering(
        SEED_SERIAL + 1,
        &[("host/vellum_desktop", b"new host")],
    ))
    .file(b"library", ok(b"library"))
    .file(b"new host", ok(b"new host"));
    let (mut poller, _) = poller(&dir.path().join("data"), &stub);
    let mut work = HostWork::new(host.clone(), |_| Ok(()));

    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));
    work.prepare(&poller);
    assert!(signals(&poller).host_ready());
    assert_eq!(fs::read(&host.exe).unwrap(), b"old host");
    // Optional groups are fetched, and unused files pruned, before the safe moment comes. Every
    // kept version's manifest can be read, so pruning may delete stored files.
    let running = poller.config.layout.version(RUNNING);
    let running_manifest = grouped_manifest(RUNNING, 10, &[]);
    fs::create_dir_all(&running).unwrap();
    fs::write(running.join(MANIFEST), &running_manifest).unwrap();
    fs::write(running.join("manifest.sig"), sign(&running_manifest)).unwrap();
    let mut groups = crate::updater::groups::Groups::new(GroupOptions {
        running_dir: None,
        wanted: Vec::new(),
        wake: None,
    });
    groups.fetch(&poller);

    work.install(&poller);
    assert_eq!(fs::read(&host.exe).unwrap(), b"new host");
    assert!(!signals(&poller).host_ready());
    assert_eq!(signals(&poller).host_failures(), 0);
    // The next poll offers the same host, which is now installed.
    work.prepare(&poller);
    assert!(!signals(&poller).host_ready());
}

#[test]
fn a_host_that_is_not_newer_downloads_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let host = running_host(dir.path(), Kind::LinuxExe, "app/vellum_desktop", "app/seed");
    let stub = Stub::default();
    stub.manifest(&offering(
        SEED_SERIAL,
        &[("host/vellum_desktop", b"new host")],
    ))
    .file(b"library", ok(b"library"));
    let (mut poller, _) = poller(&dir.path().join("data"), &stub);
    let mut work = HostWork::new(host.clone(), |_| Ok(()));

    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));
    work.prepare(&poller);
    assert!(!signals(&poller).host_ready());
    assert!(
        stub.seen()
            .iter()
            .all(|(url, _, _)| !url.ends_with(&sha256(b"new host")))
    );
}

#[test]
fn a_failed_install_leaves_the_host_counts_one_failure_and_tries_again_after_the_next_poll() {
    let dir = tempfile::tempdir().unwrap();
    let host = running_host(
        dir.path(),
        Kind::MacBundle,
        "Vellum.app/Contents/MacOS/vellum_desktop",
        "Vellum.app/Contents/Resources/seed",
    );
    let bundle = [
        (
            "host/Vellum.app/Contents/MacOS/vellum_desktop",
            b"new host".as_slice(),
        ),
        ("host/Vellum.app/Contents/Info.plist", b"plist".as_slice()),
    ];
    let stub = Stub::default();
    stub.manifest(&offering(SEED_SERIAL + 1, &bundle))
        .file(b"library", ok(b"library"))
        .file(b"new host", ok(b"new host"))
        .file(b"plist", ok(b"plist"));
    let (mut poller, _) = poller(&dir.path().join("data"), &stub);
    let mut work = HostWork::new(host.clone(), rejects);

    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));
    work.prepare(&poller);
    work.install(&poller);
    assert_eq!(signals(&poller).host_failures(), 1);
    assert!(!signals(&poller).host_ready());
    assert_eq!(fs::read(&host.exe).unwrap(), b"old host");
    assert!(!dir.path().join("Vellum.app.old").exists());

    // The files stay in the store, so the next poll offers the host again without a download.
    let requests = stub.seen().len();
    work.prepare(&poller);
    assert!(signals(&poller).host_ready());
    assert_eq!(stub.seen().len(), requests);
    work.install(&poller);
    assert_eq!(signals(&poller).host_failures(), 2);
}
