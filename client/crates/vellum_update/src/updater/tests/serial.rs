//! The serial the updater accepted: an older release never replaces a newer one that was
//! accepted, before or after a restart, while the accepted manifest itself can resume.

use super::*;

const OTHER: &str = "2222222222222222222222222222222222222222";

fn read(dir: &Path) -> Current {
    Current::read(&Layout::new(dir).current_file())
        .unwrap()
        .unwrap()
}

#[test]
fn a_lower_serial_never_replaces_an_accepted_release_even_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let newer = manifest(12, &[("libvellum.dylib", b"library")]);
    let older = grouped_manifest(OTHER, 11, &[("libvellum.dylib", b"older", "base")]);
    let stub = Stub::default();
    stub.manifest(&newer)
        .file(b"library", ok(b"library"))
        .manifest(&older)
        .file(b"older", ok(b"older"));
    let (mut first, _) = poller(dir.path(), &stub);
    assert_eq!(first.poll(), Outcome::Built(SHA.to_owned()));
    let accepted = read(dir.path()).accepted.unwrap();
    assert_eq!((accepted.serial, accepted.sha.as_str()), (12, SHA));
    let refused = Outcome::Refused(Refusal::Serial {
        manifest: 11,
        current: 12,
    });
    assert_eq!(first.poll(), refused);
    assert_eq!(first.shared.ready().as_deref(), Some(SHA));

    // A restart forgets what the updater kept in memory; `current.json` still refuses.
    stub.manifest(&older).manifest(&newer);
    let (mut second, _) = poller(dir.path(), &stub);
    assert_eq!(second.poll(), refused);
    assert_eq!(second.poll(), Outcome::Present(SHA.to_owned()));
    assert_eq!(second.shared.ready().as_deref(), Some(SHA));
    assert!(!Layout::new(dir.path()).version(OTHER).exists());
}

#[test]
fn an_interrupted_download_of_the_accepted_manifest_resumes_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = manifest(12, &[("libvellum.dylib", b"library")]);
    let stub = Stub::default();
    // The app closes after the manifest is accepted and before the file arrives.
    stub.manifest(&bytes);
    let (mut first, _) = poller(dir.path(), &stub);
    first.shared.flags().stop = true;
    assert_eq!(first.poll(), Outcome::Stopped);
    assert_eq!(read(dir.path()).accepted.unwrap().serial, 12);

    stub.manifest(&bytes).file(b"library", ok(b"library"));
    let (mut second, _) = poller(dir.path(), &stub);
    assert_eq!(second.poll(), Outcome::Built(SHA.to_owned()));
}

#[test]
fn the_same_serial_with_another_manifest_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let accepted = manifest(12, &[("libvellum.dylib", b"library")]);
    let other = grouped_manifest(OTHER, 12, &[("libvellum.dylib", b"other", "base")]);
    let stub = Stub::default();
    stub.manifest(&accepted)
        .file(b"library", ok(b"library"))
        .manifest(&other);
    let (mut poller, _) = poller(dir.path(), &stub);
    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));
    assert_eq!(
        poller.poll(),
        Outcome::Refused(Refusal::Serial {
            manifest: 12,
            current: 12
        })
    );
}

#[test]
fn a_rollback_naming_the_running_commit_raises_its_serial() {
    let dir = tempfile::tempdir().unwrap();
    let layout = Layout::new(dir.path());
    Current::new(RUNNING.to_owned(), 10, "public".to_owned())
        .write(&layout.current_file())
        .unwrap();
    let stub = Stub::default();
    stub.manifest(&grouped_manifest(
        RUNNING,
        12,
        &[("libvellum.dylib", b"library", "base")],
    ));
    let (mut poller, _) = poller(dir.path(), &stub);
    assert_eq!(poller.poll(), Outcome::Running);
    let current = read(dir.path());
    assert_eq!((current.current.as_str(), current.serial), (RUNNING, 12));
}

#[test]
fn a_version_marked_bad_is_not_downloaded_again() {
    let dir = tempfile::tempdir().unwrap();
    let layout = Layout::new(dir.path());
    let mut current = Current::new(RUNNING.to_owned(), 10, "public".to_owned());
    current.mark_bad(SHA);
    current.write(&layout.current_file()).unwrap();
    let stub = Stub::default();
    stub.manifest(&manifest(12, &[("libvellum.dylib", b"library")]))
        .file(b"library", ok(b"library"));
    let (mut poller, _) = poller(dir.path(), &stub);
    assert_eq!(
        poller.poll(),
        Outcome::Refused(Refusal::Bad(SHA.to_owned()))
    );
    assert_eq!(files_under(dir.path()), ["update/current.json"]);
}
