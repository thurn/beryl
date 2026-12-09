use super::*;

#[test]
fn unsafe_paths_in_manifest_are_refused_before_creating_any_files() {
    for files in [
        vec![
            ("libvellum.dylib", b"library".as_slice(), "base"),
            ("LIBVELLUM.DYLIB", b"alias".as_slice(), "base"),
        ],
        vec![
            ("libvellum.dylib", b"library".as_slice(), "base"),
            ("data/CON.txt", b"device".as_slice(), "base"),
        ],
        vec![
            ("data/cards", b"library".as_slice(), "base"),
            ("DATA/cards/ja.bin", b"table".as_slice(), "cards-ja"),
        ],
    ] {
        let dir = tempfile::tempdir().unwrap();
        let bytes = grouped_manifest(SHA, 11, &files);
        let stub = Stub::default();
        stub.manifest(&bytes);
        for &(_, contents, _) in &files {
            stub.file(contents, ok(contents));
        }
        let (mut poller, _) = poller(dir.path(), &stub);
        assert!(matches!(poller.poll(), Outcome::Refused(Refusal::Path(_))));
        assert!(files_under(dir.path()).is_empty());
        assert_eq!(poller.shared.ready(), None);
    }
}

#[test]
fn corrupt_cached_store_entry_is_repaired_and_never_reported_ready() {
    let dir = tempfile::tempdir().unwrap();
    let library = b"good library bytes";
    let bytes = manifest(11, &[("libvellum.dylib", library)]);
    let layout = Layout::new(dir.path());
    fs::create_dir_all(layout.store()).unwrap();
    fs::write(layout.stored(&sha256(library)), b"corrupt store data").unwrap();

    // When the server returns a bad file, the corrupt store entry must not be reported ready.
    let stub = Stub::default();
    stub.manifest(&bytes)
        .file(library, ok(b"wrong bytes from!!"));
    let (mut poller, _) = poller(dir.path(), &stub);
    assert!(matches!(poller.poll(), Outcome::Mismatch(_)));
    assert_eq!(poller.shared.ready(), None);
    assert!(!layout.is_complete(SHA));

    // When the server returns the valid file, the corrupt entry is replaced and verified.
    stub.manifest(&bytes).file(library, ok(library));
    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));
    assert_eq!(poller.shared.ready().as_deref(), Some(SHA));
    assert_eq!(
        fs::read(layout.version(SHA).join("libvellum.dylib")).unwrap(),
        library
    );
    assert_eq!(fs::read(layout.stored(&sha256(library))).unwrap(), library);
}

#[test]
fn corrupt_installed_base_file_is_revalidated_and_never_reported_present() {
    let dir = tempfile::tempdir().unwrap();
    let library = b"valid base library";
    let bytes = manifest(11, &[("libvellum.dylib", library)]);
    let stub = Stub::default();
    stub.manifest(&bytes).file(library, ok(library));
    let (mut first, _) = poller(dir.path(), &stub);
    assert_eq!(first.poll(), Outcome::Built(SHA.to_owned()));

    // Corrupt both the installed base file and the cached store entry, leaving manifest.json intact.
    let layout = Layout::new(dir.path());
    fs::write(
        layout.version(SHA).join("libvellum.dylib"),
        b"corrupt base!!!!!",
    )
    .unwrap();
    fs::write(layout.stored(&sha256(library)), b"corrupt store!!!!").unwrap();

    // A fresh poller must not trust manifest.json alone: it detects corruption and refuses to
    // report the version ready when the repair fails.
    let bad_stub = Stub::default();
    bad_stub
        .manifest(&bytes)
        .file(library, ok(b"still wrong bytes!"));
    let (mut second, _) = poller(dir.path(), &bad_stub);
    assert!(matches!(second.poll(), Outcome::Mismatch(_)));
    assert_eq!(second.shared.ready(), None);

    // Once the server provides valid bytes, a subsequent poll rebuilds and publishes it.
    bad_stub.manifest(&bytes).file(library, ok(library));
    assert_eq!(second.poll(), Outcome::Built(SHA.to_owned()));
    assert_eq!(second.shared.ready().as_deref(), Some(SHA));
    assert_eq!(
        fs::read(layout.version(SHA).join("libvellum.dylib")).unwrap(),
        library
    );
}

#[test]
fn failed_publication_is_retryable_and_omitted_optional_groups_do_not_block_base() {
    let dir = tempfile::tempdir().unwrap();
    let library = b"base library";
    let ja = b"optional japanese table";
    let bytes = grouped_manifest(
        SHA,
        11,
        &[
            ("libvellum.dylib", library, "base"),
            ("data/cards-ja.bin", ja, "cards-ja"),
        ],
    );
    let layout = Layout::new(dir.path());
    // Block publication by placing a directory where manifest.json belongs.
    fs::create_dir_all(layout.manifest(SHA)).unwrap();

    let stub = Stub::default();
    stub.answer(
        MANIFEST_URL,
        Answer {
            status: 200,
            etag: Some("\"v11\"".to_owned()),
            body: bytes.clone(),
        },
    )
    .answer(&format!("{MANIFEST_URL}.sig"), ok(&sign(&bytes)))
    .file(library, ok(library));
    let (mut first_poller, _) = poller(dir.path(), &stub);
    assert!(matches!(first_poller.poll(), Outcome::Failed(_)));
    assert_eq!(first_poller.shared.ready(), None);
    assert!(!layout.is_complete(SHA));

    // Clear the publication obstacle and retry: the verified store file is reused without
    // re-downloading and the omitted optional group does not block publication.
    fs::remove_dir(layout.manifest(SHA)).unwrap();
    stub.manifest(&bytes);
    assert_eq!(first_poller.poll(), Outcome::Built(SHA.to_owned()));
    assert_eq!(first_poller.shared.ready().as_deref(), Some(SHA));
    assert!(layout.is_complete(SHA));
    assert!(!layout.version(SHA).join("data/cards-ja.bin").exists());

    // A fresh poller revalidating the ready version succeeds even with optional groups omitted.
    let stub2 = Stub::default();
    stub2.manifest(&bytes);
    let (mut second_poller, _) = poller(dir.path(), &stub2);
    assert_eq!(second_poller.poll(), Outcome::Present(SHA.to_owned()));
    assert_eq!(second_poller.shared.ready().as_deref(), Some(SHA));
}

#[cfg(unix)]
#[test]
fn symlinked_update_destinations_are_rejected_and_leave_outside_sentinel_untouched() {
    use std::os::unix::fs::symlink;

    enum Trap {
        UpdateDir,
        StagingPart,
        StoreFile,
        VersionAssetsDir,
        VersionFile,
        VersionManifest,
    }

    let library = b"library payload";
    let assets = b"assets payload";
    let bytes = manifest(
        11,
        &[("libvellum.dylib", library), ("assets/pack.bin", assets)],
    );

    for trap in [
        Trap::UpdateDir,
        Trap::StagingPart,
        Trap::StoreFile,
        Trap::VersionAssetsDir,
        Trap::VersionFile,
        Trap::VersionManifest,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let sentinel = outside.path().join("sentinel.txt");
        fs::write(&sentinel, "outside-sentinel").unwrap();
        let layout = Layout::new(dir.path());

        match trap {
            Trap::UpdateDir => {
                symlink(outside.path(), layout.root()).unwrap();
            }
            Trap::StagingPart => {
                fs::create_dir_all(layout.staging()).unwrap();
                symlink(&sentinel, layout.partial(&sha256(library))).unwrap();
            }
            Trap::StoreFile => {
                fs::create_dir_all(layout.store()).unwrap();
                symlink(&sentinel, layout.stored(&sha256(library))).unwrap();
            }
            Trap::VersionAssetsDir => {
                fs::create_dir_all(layout.version(SHA)).unwrap();
                fs::write(outside.path().join("pack.bin"), "outside-sentinel").unwrap();
                symlink(outside.path(), layout.version(SHA).join("assets")).unwrap();
            }
            Trap::VersionFile => {
                fs::create_dir_all(layout.version(SHA)).unwrap();
                symlink(&sentinel, layout.version(SHA).join("libvellum.dylib")).unwrap();
            }
            Trap::VersionManifest => {
                fs::create_dir_all(layout.version(SHA)).unwrap();
                symlink(&sentinel, layout.manifest(SHA)).unwrap();
            }
        }

        let stub = Stub::default();
        stub.manifest(&bytes)
            .file(library, ok(library))
            .file(assets, ok(assets));
        let (mut poller, _) = poller(dir.path(), &stub);
        assert!(matches!(poller.poll(), Outcome::Failed(_)));
        assert_eq!(poller.shared.ready(), None);
        assert_eq!(fs::read_to_string(&sentinel).unwrap(), "outside-sentinel");
        if matches!(trap, Trap::VersionAssetsDir) {
            assert_eq!(
                fs::read_to_string(outside.path().join("pack.bin")).unwrap(),
                "outside-sentinel"
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn alternate_symlinked_data_root_is_allowed() {
    use std::os::unix::fs::symlink;

    let real = tempfile::tempdir().unwrap();
    let link_parent = tempfile::tempdir().unwrap();
    let alt_data = link_parent.path().join("relocated-data");
    symlink(real.path(), &alt_data).unwrap();

    let library = b"library bytes";
    let bytes = manifest(11, &[("libvellum.dylib", library)]);
    let stub = Stub::default();
    stub.manifest(&bytes).file(library, ok(library));
    let (mut poller, _) = poller(&alt_data, &stub);
    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));
    assert_eq!(poller.shared.ready().as_deref(), Some(SHA));
    assert!(Layout::new(&alt_data).is_complete(SHA));
    assert_eq!(
        fs::read(
            Layout::new(real.path())
                .version(SHA)
                .join("libvellum.dylib")
        )
        .unwrap(),
        library
    );
}
