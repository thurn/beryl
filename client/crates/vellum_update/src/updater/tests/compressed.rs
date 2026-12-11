//! Downloads through a file's zstd-compressed copy, `files/<sha256>.zst`.

use ruzstd::encoding::{CompressionLevel, compress_to_vec};

use super::*;

/// A library of 300 KiB, more than one download piece, that compresses well.
fn library() -> Vec<u8> {
    (0..300 * 1024).map(|i| (i % 251) as u8).collect()
}

fn zstd(bytes: &[u8]) -> Vec<u8> {
    compress_to_vec(bytes, CompressionLevel::Fastest)
}

fn file_url(contents: &[u8]) -> String {
    format!("{ORIGIN}/files/{}", sha256(contents))
}

fn copy_url(contents: &[u8]) -> String {
    format!("{}.zst", file_url(contents))
}

/// The addresses the stub was asked for, in order.
fn urls(stub: &Stub) -> Vec<String> {
    stub.seen().into_iter().map(|(url, _, _)| url).collect()
}

/// Polls once with the update folder `dir`.
fn poll_library(stub: &Stub, dir: &Path) -> Outcome {
    let (mut poller, _) = poller(dir, stub);
    poller.poll()
}

fn assert_built(dir: &Path, library: &[u8]) {
    let layout = Layout::new(dir);
    assert!(layout.is_complete(SHA));
    assert_eq!(
        fs::read(layout.version(SHA).join("libvellum.dylib")).unwrap(),
        library
    );
    assert!(files_under(&layout.staging()).is_empty());
}

#[test]
fn a_file_with_a_compressed_copy_downloads_only_the_copy() {
    let dir = tempfile::tempdir().unwrap();
    let library = library();
    let copy = zstd(&library);
    assert!(copy.len() * 10 < library.len());
    let stub = Stub::default();
    stub.manifest(&manifest(11, &[("libvellum.dylib", &library)]))
        .copy(&library, ok(&copy));

    assert_eq!(
        poll_library(&stub, dir.path()),
        Outcome::Built(SHA.to_owned())
    );
    assert_built(dir.path(), &library);
    assert!(!urls(&stub).contains(&file_url(&library)));
    assert!(urls(&stub).contains(&copy_url(&library)));
}

#[test]
fn a_copy_that_decodes_to_other_bytes_falls_back_to_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let library = library();
    let mut other = library.clone();
    other[1000] ^= 1;
    let stub = Stub::default();
    stub.manifest(&manifest(11, &[("libvellum.dylib", &library)]))
        .copy(&library, ok(&zstd(&other)))
        .file(&library, ok(&library));

    assert_eq!(
        poll_library(&stub, dir.path()),
        Outcome::Built(SHA.to_owned())
    );
    assert_built(dir.path(), &library);
    assert_eq!(urls(&stub)[2..], [copy_url(&library), file_url(&library)]);
}

#[test]
fn a_copy_that_is_not_zstd_or_decodes_too_long_falls_back_to_the_file() {
    let library = library();
    let mut longer = library.clone();
    longer.extend_from_slice(b"more");
    for copy in [vec![0x42; 1000], zstd(&longer)] {
        let dir = tempfile::tempdir().unwrap();
        let stub = Stub::default();
        stub.manifest(&manifest(11, &[("libvellum.dylib", &library)]))
            .copy(&library, ok(&copy))
            .file(&library, ok(&library));

        assert_eq!(
            poll_library(&stub, dir.path()),
            Outcome::Built(SHA.to_owned())
        );
        assert_built(dir.path(), &library);
    }
}

#[test]
fn a_copy_cut_short_resumes_where_it_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let library = library();
    let copy = zstd(&library);
    let half = copy.len() / 2;
    let stub = Stub::default();
    stub.manifest(&manifest(11, &[("libvellum.dylib", &library)]))
        .copy(&library, ok(&copy[..half]))
        .cut(&copy_url(&library))
        .copy(
            &library,
            Answer {
                status: 206,
                etag: None,
                body: copy[half..].to_vec(),
            },
        );

    assert_eq!(
        poll_library(&stub, dir.path()),
        Outcome::Built(SHA.to_owned())
    );
    assert_built(dir.path(), &library);
    let seen = stub.seen();
    let copies: Vec<u64> = seen
        .iter()
        .filter(|(url, _, _)| *url == copy_url(&library))
        .map(|&(_, _, from)| from)
        .collect();
    assert_eq!(copies, [0, half as u64]);
    assert!(!urls(&stub).contains(&file_url(&library)));
}

#[test]
fn a_partial_file_resumes_the_file_and_discards_a_partial_copy() {
    let dir = tempfile::tempdir().unwrap();
    let library = library();
    let layout = Layout::new(dir.path());
    fs::create_dir_all(layout.staging()).unwrap();
    fs::write(layout.partial(&sha256(&library)), &library[..1000]).unwrap();
    fs::write(layout.compressed_partial(&sha256(&library)), b"stale").unwrap();
    let stub = Stub::default();
    stub.manifest(&manifest(11, &[("libvellum.dylib", &library)]))
        .file(
            &library,
            Answer {
                status: 206,
                etag: None,
                body: library[1000..].to_vec(),
            },
        );

    assert_eq!(
        poll_library(&stub, dir.path()),
        Outcome::Built(SHA.to_owned())
    );
    assert_built(dir.path(), &library);
    assert_eq!(stub.seen()[2..], [(file_url(&library), None, 1000)]);
}
