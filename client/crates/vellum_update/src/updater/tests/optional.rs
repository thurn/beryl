use super::*;
use crate::updater::groups::Groups;

const JA: &[u8] = b"Japanese printing table";
const FONT: &[u8] = b"Japanese font";
const FR: &[u8] = b"French printing table";
// These paths are inside the temporary versions built by the test manifest.
const JA_PATH: &str = "data/cards-ja.bin";
const FONT_PATH: &str = "data/fonts/ja/noto.ttf";
const FILES: &[(&str, &[u8], &str)] = &[
    ("libvellum.dylib", b"library", "base"),
    (JA_PATH, JA, "cards-ja"),
    (FONT_PATH, FONT, "font-ja"),
    ("data/cards-fr.bin", FR, "cards-fr"),
];

fn manifest_at(dir: &Path, sha: &str, serial: u64) {
    let bytes = grouped_manifest(sha, serial, FILES);
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(MANIFEST), &bytes).unwrap();
    fs::write(dir.join("manifest.sig"), sign(&bytes)).unwrap();
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn wanted(groups: &[&str]) -> Groups {
    Groups::new(GroupOptions {
        running_dir: None,
        wanted: names(groups),
        wake: None,
    })
}

fn group_names(poller: &Poller) -> Vec<String> {
    poller
        .shared
        .groups_ready
        .lock()
        .unwrap()
        .iter()
        .map(|group| group.name.clone())
        .collect()
}

#[test]
fn english_fetches_nothing_and_japanese_fetches_only_its_table_and_font() {
    let dir = tempfile::tempdir().unwrap();
    let stub = Stub::default();
    let (poller, _) = poller(dir.path(), &stub);
    let layout = &poller.config.layout;
    manifest_at(&layout.version(RUNNING), RUNNING, 10);
    let mut groups = wanted(&[]);
    assert_eq!(groups.fetch(&poller), POLL_INTERVAL);
    assert!(stub.seen().is_empty());

    stub.file(JA, ok(JA)).file(FONT, ok(FONT));
    groups.set_wanted(&poller, names(&["cards-ja", "font-ja"]));
    assert_eq!(groups.fetch(&poller), POLL_INTERVAL);
    assert_eq!(stub.seen().len(), 2);
    assert_eq!(group_names(&poller), ["cards-ja", "font-ja"]);
    for (path, bytes, _) in &FILES[1..3] {
        assert_eq!(
            fs::read(layout.version(RUNNING).join(path)).unwrap(),
            *bytes
        );
        assert_eq!(fs::read(layout.stored(&sha256(bytes))).unwrap(), *bytes);
    }
}

#[test]
fn a_locale_change_wakes_the_updater_and_fetches_from_the_seed_manifest() {
    struct ObservePoll(Stub, mpsc::Sender<()>);
    impl Http for ObservePoll {
        fn get(&self, request: &Request<'_>) -> io::Result<Response> {
            if request.url == MANIFEST_URL {
                let _ = self.1.send(());
            }
            self.0.get(request)
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let seed = dir.path().join("seed");
    manifest_at(&seed, RUNNING, 10);
    let stub = Stub::default();
    stub.file(JA, ok(JA));
    let (ready, notifications) = mpsc::channel();
    let (polled, polls) = mpsc::channel();
    let updater = Updater::start_with_groups(
        config(dir.path(), ORIGIN),
        Box::new(ObservePoll(stub.clone(), polled)),
        || {},
        Some(GroupOptions {
            running_dir: Some(seed.clone()),
            wanted: Vec::new(),
            wake: Some(Arc::new(move || ready.send(()).unwrap())),
        }),
    );
    // The initial pass with English has reached the channel poll. The next locale must be
    // serviced even though the scheduled channel poll is still half an hour away.
    polls.recv_timeout(Duration::from_secs(60)).unwrap();
    assert!(stub.seen().iter().all(|request| request.0 == MANIFEST_URL));
    updater.set_wanted_groups(names(&["cards-ja"]));
    notifications.recv_timeout(Duration::from_secs(60)).unwrap();
    let groups = updater.take_ready_groups();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].name, "cards-ja");
    let layout = Layout::new(dir.path());
    assert_eq!(groups[0].files.len(), 1);
    assert_eq!(
        groups[0].files[0].path,
        layout.version(RUNNING).join(JA_PATH)
    );
    assert_eq!(groups[0].files[0].bytes, JA);
    assert_eq!(fs::read(&groups[0].files[0].path).unwrap(), JA);
    assert!(!layout.is_complete(RUNNING));
    assert!(!seed.join(JA_PATH).exists());
}

#[test]
fn a_missing_optional_file_does_not_hold_back_a_swap_or_another_group() {
    let dir = tempfile::tempdir().unwrap();
    let stub = Stub::default();
    stub.manifest(&grouped_manifest(SHA, 11, FILES))
        .file(b"library", ok(b"library"))
        .file(FONT, ok(FONT));
    let (mut poller, _) = poller(dir.path(), &stub);
    let layout = Layout::new(dir.path());
    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));
    assert_eq!(poller.shared.ready().as_deref(), Some(SHA));
    assert!(layout.is_complete(SHA));

    let mut groups = wanted(&["cards-ja", "font-ja"]);
    assert_eq!(groups.fetch(&poller), FIRST_RETRY);
    assert_eq!(poller.shared.ready().as_deref(), Some(SHA));
    assert!(!layout.version(SHA).join(JA_PATH).exists());
    assert_eq!(fs::read(layout.version(SHA).join(FONT_PATH)).unwrap(), FONT);
    assert!(
        group_names(&poller).is_empty(),
        "the next version's assets go to the next client"
    );
}

#[test]
fn a_corrupt_file_is_removed_and_the_group_retries_until_verified() {
    let dir = tempfile::tempdir().unwrap();
    let stub = Stub::default();
    let (poller, _) = poller(dir.path(), &stub);
    let layout = &poller.config.layout;
    manifest_at(&layout.version(RUNNING), RUNNING, 10);
    let stored = layout.stored(&sha256(JA));
    let linked = layout.version(RUNNING).join(JA_PATH);
    fs::create_dir_all(layout.store()).unwrap();
    fs::write(&stored, vec![0; JA.len()]).unwrap();
    crate::link_or_copy(&stored, &linked).unwrap();

    stub.file(JA, ok(&[1; JA.len()])).file(JA, ok(JA));
    let mut groups = wanted(&["cards-ja"]);
    assert_eq!(groups.fetch(&poller), FIRST_RETRY);
    assert!(!linked.exists());
    assert!(!stored.exists());
    assert!(!layout.partial(&sha256(JA)).exists());
    assert!(group_names(&poller).is_empty());
    assert_eq!(groups.fetch(&poller), POLL_INTERVAL);
    assert_eq!(fs::read(linked).unwrap(), JA);
    assert_eq!(group_names(&poller), ["cards-ja"]);
}

#[test]
fn cleanup_prunes_unwanted_groups_but_preserves_base_and_wanted_groups() {
    let dir = tempfile::tempdir().unwrap();
    let stub = Stub::default();
    let (poller, _) = poller(dir.path(), &stub);
    let layout = &poller.config.layout;
    let mut current = Current::new(RUNNING.to_owned(), 10, "public".to_owned());
    current.previous = Some(SHA.to_owned());
    current.write(&layout.current_file()).unwrap();
    fs::create_dir_all(layout.store()).unwrap();
    for sha in [RUNNING, SHA] {
        manifest_at(&layout.version(sha), sha, 10);
    }
    for (path, contents, _) in FILES {
        let stored = layout.stored(&sha256(contents));
        fs::write(&stored, contents).unwrap();
        for sha in [RUNNING, SHA] {
            crate::link_or_copy(&stored, &layout.version(sha).join(path)).unwrap();
        }
    }
    let mut groups = wanted(&["cards-ja", "font-ja"]);
    groups.set_wanted(&poller, names(&["cards-fr"]));
    assert_eq!(groups.fetch(&poller), POLL_INTERVAL);
    assert!(stub.seen().is_empty());
    for (path, contents, group) in FILES {
        let kept = matches!(*group, "base" | "cards-fr");
        for sha in [RUNNING, SHA] {
            assert_eq!(layout.version(sha).join(path).exists(), kept, "{path}");
        }
        assert_eq!(layout.stored(&sha256(contents)).exists(), kept, "{path}");
    }
    assert_eq!(group_names(&poller), ["cards-fr"]);
}

#[test]
fn an_optional_download_resumes_after_an_incomplete_response() {
    let dir = tempfile::tempdir().unwrap();
    let stub = Stub::default();
    let (poller, _) = poller(dir.path(), &stub);
    let layout = &poller.config.layout;
    manifest_at(&layout.version(RUNNING), RUNNING, 10);
    stub.file(JA, ok(&JA[..5])).file(
        JA,
        Answer {
            status: 206,
            etag: None,
            body: JA[5..].to_vec(),
        },
    );
    let mut groups = wanted(&["cards-ja"]);
    assert_eq!(groups.fetch(&poller), FIRST_RETRY);
    assert_eq!(fs::read(layout.partial(&sha256(JA))).unwrap(), JA[..5]);
    assert!(group_names(&poller).is_empty());

    assert_eq!(groups.fetch(&poller), POLL_INTERVAL);
    assert_eq!(group_names(&poller), ["cards-ja"]);
    assert_eq!(
        stub.seen()
            .iter()
            .map(|request| request.2)
            .collect::<Vec<_>>(),
        [0, 5]
    );
}

#[test]
fn modified_preexisting_font_and_truncated_record_table_are_rejected_and_refetched() {
    let table_64 = [0xABu8; 64];
    let table_32 = &table_64[..32];
    let font_bytes = b"verified japanese font bytes";
    let mut modified_font = font_bytes.to_vec();
    modified_font[0] ^= 0xFF;

    let files = [
        ("libvellum.dylib", b"library".as_slice(), "base"),
        (JA_PATH, table_64.as_slice(), "cards-ja"),
        (FONT_PATH, font_bytes.as_slice(), "font-ja"),
    ];
    let dir = tempfile::tempdir().unwrap();
    let stub = Stub::default();
    let (poller, _) = poller(dir.path(), &stub);
    let layout = &poller.config.layout;
    let manifest_bytes = grouped_manifest(RUNNING, 10, &files);
    fs::create_dir_all(layout.version(RUNNING)).unwrap();
    fs::write(layout.version(RUNNING).join(MANIFEST), &manifest_bytes).unwrap();
    fs::write(
        layout.version(RUNNING).join("manifest.sig"),
        sign(&manifest_bytes),
    )
    .unwrap();
    fs::create_dir_all(layout.store()).unwrap();

    // Preexisting table missing one whole 32-byte record (still 32-byte aligned) and a
    // preexisting font modified in place with the same length.
    let stored_table = layout.stored(&sha256(&table_64));
    let linked_table = layout.version(RUNNING).join(JA_PATH);
    fs::write(&stored_table, table_32).unwrap();
    crate::link_or_copy(&stored_table, &linked_table).unwrap();

    let stored_font = layout.stored(&sha256(font_bytes));
    let linked_font = layout.version(RUNNING).join(FONT_PATH);
    fs::write(&stored_font, &modified_font).unwrap();
    crate::link_or_copy(&stored_font, &linked_font).unwrap();

    stub.file(&table_64, ok(&table_64))
        .file(font_bytes, ok(font_bytes));
    let mut groups = wanted(&["cards-ja", "font-ja"]);
    assert_eq!(groups.fetch(&poller), POLL_INTERVAL);
    assert_eq!(stub.seen().len(), 2);

    let ready = std::mem::take(&mut *poller.shared.groups_ready.lock().unwrap());
    assert_eq!(ready.len(), 2);
    assert_eq!(ready[0].name, "cards-ja");
    assert_eq!(ready[0].files[0].bytes, table_64);
    assert_eq!(ready[1].name, "font-ja");
    assert_eq!(ready[1].files[0].bytes, font_bytes);
}

#[cfg(unix)]
#[test]
fn optional_group_install_and_prune_refuse_symlinked_destinations() {
    use std::os::unix::fs::symlink;

    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let sentinel = outside.path().join("cards-ja.bin");
    fs::write(&sentinel, "outside-sentinel").unwrap();

    let stub = Stub::default();
    stub.file(JA, ok(JA));
    let (poller, _) = poller(dir.path(), &stub);
    let layout = &poller.config.layout;
    manifest_at(&layout.version(RUNNING), RUNNING, 10);
    symlink(outside.path(), layout.version(RUNNING).join("data")).unwrap();

    let mut groups = wanted(&["cards-ja"]);
    assert_eq!(groups.fetch(&poller), FIRST_RETRY);
    assert!(group_names(&poller).is_empty());
    assert_eq!(fs::read_to_string(&sentinel).unwrap(), "outside-sentinel");

    // Pruning an unwanted group also refuses to traverse the symlinked directory.
    groups.set_wanted(&poller, Vec::new());
    assert_eq!(groups.fetch(&poller), POLL_INTERVAL);
    assert_eq!(fs::read_to_string(&sentinel).unwrap(), "outside-sentinel");
}
