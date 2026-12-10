//! What a poll reports for the app's log.

use std::cell::RefCell;

use serde_json::Value;

use super::*;

thread_local! {
    /// The reports made on this test's thread: the polls these tests make run on it.
    static SEEN: RefCell<Vec<(Severity, String, Value)>> = const { RefCell::new(Vec::new()) };
}

fn record(severity: Severity, message: &str, data: Value) {
    SEEN.with(|seen| seen.borrow_mut().push((severity, message.to_owned(), data)));
}

#[test]
fn a_download_reports_its_size_each_retry_and_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let contents: Vec<u8> = (0..=255).cycle().take(1000).collect();
    let bytes = manifest(11, &[("libvellum.dylib", &contents)]);
    let stub = Stub::default();
    stub.manifest(&bytes)
        .file(&contents, ok(&contents[..400]))
        .file(
            &contents,
            Answer {
                status: 206,
                etag: None,
                body: contents[400..].to_vec(),
            },
        );
    let (mut poller, _) = poller(dir.path(), &stub);
    poller.config.report = record;
    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));
    let seen = SEEN.with(RefCell::take);
    let messages: Vec<(Severity, &str)> = seen
        .iter()
        .map(|(severity, message, _)| (*severity, message.as_str()))
        .collect();
    assert_eq!(
        messages,
        [
            (Severity::Info, "new version"),
            (Severity::Warn, "download retry"),
            (Severity::Info, "downloaded"),
        ]
    );
    assert_eq!(seen[0].2["sha"], SHA);
    assert_eq!(seen[0].2["files"], 1);
    assert_eq!(seen[0].2["bytes"], 1000);
    assert_eq!(seen[1].2["path"], "libvellum.dylib");
    assert_eq!(seen[1].2["delay_ms"], 5000);
    assert_eq!(seen[2].2["files"], 1);
    assert_eq!(seen[2].2["bytes"], 1000);
}

#[test]
fn a_version_already_in_the_store_downloads_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = manifest(11, &[("libvellum.dylib", b"library")]);
    let stub = Stub::default();
    stub.manifest(&bytes).file(b"library", ok(b"library"));
    let (mut poller, _) = poller(dir.path(), &stub);
    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));
    fs::remove_dir_all(Layout::new(dir.path()).version(SHA)).unwrap();
    let stub = Stub::default();
    stub.manifest(&bytes);
    let (mut poller, _) = super::poller(dir.path(), &stub);
    poller.config.report = record;
    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));
    let seen = SEEN.with(RefCell::take);
    assert_eq!(seen[1].1, "downloaded");
    assert_eq!(seen[1].2["files"], 0);
    assert_eq!(seen[1].2["bytes"], 0);
}
