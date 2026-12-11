//! Downloads through a file's patch from the running version's file at the same path,
//! `files/<sha256>.from-<base sha256>`.

use super::*;

/// The patch that makes [`library`] from [`base`], made with Python's `compression.zstd` as the
/// publisher makes one (`patch` in `vellum_tools.publish.release`):
///
/// ```python
/// zstd.compress(new, options={P.compression_level: 19, P.window_log: 19},
///               zstd_dict=zstd.ZstdDict(old, is_raw=True).as_prefix)
/// ```
///
/// with `old` and `new` made as [`base`] and [`library`] make them.
const PATCH: &[u8] = include_bytes!("library.patch");

/// `len` bytes of xorshift32 output from `seed`, which no compressor can shrink on their own.
fn noise(len: usize, seed: u32) -> Vec<u8> {
    let mut x = seed;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 24) as u8
        })
        .collect()
}

/// The running version's library, 300 KiB.
fn base() -> Vec<u8> {
    noise(300 * 1024, 1)
}

/// The new version's library: the base with 1000 bytes inserted and one byte changed.
fn library() -> Vec<u8> {
    let old = base();
    let mut new = old[..100_000].to_vec();
    new.extend(noise(1000, 2));
    new.extend(&old[100_000..]);
    new[200_000] ^= 0xFF;
    new
}

fn file_url(contents: &[u8]) -> String {
    format!("{ORIGIN}/files/{}", sha256(contents))
}

fn patch_url() -> String {
    format!("{}.from-{}", file_url(&library()), sha256(&base()))
}

/// The addresses the stub was asked for after the manifest and its signature.
fn files_asked(stub: &Stub) -> Vec<String> {
    stub.seen()
        .into_iter()
        .map(|(url, _, _)| url)
        .filter(|url| url.contains("/files/"))
        .collect()
}

/// An update folder whose running version lists the base, with `stored` in the store under the
/// base's SHA-256 when given.
fn running_with(stored: Option<&[u8]>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let layout = Layout::new(dir.path());
    let base = base();
    fs::create_dir_all(layout.version(RUNNING)).unwrap();
    fs::write(
        layout.manifest(RUNNING),
        grouped_manifest(RUNNING, 10, &[("libvellum.dylib", &base, "base")]),
    )
    .unwrap();
    if let Some(stored) = stored {
        fs::create_dir_all(layout.store()).unwrap();
        fs::write(layout.stored(&sha256(&base)), stored).unwrap();
    }
    dir
}

fn poll_library(stub: &Stub, dir: &Path) {
    let library = library();
    stub.manifest(&manifest(11, &[("libvellum.dylib", &library)]));
    let (mut poller, _) = poller(dir, stub);
    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));
    let layout = Layout::new(dir);
    assert_eq!(
        fs::read(layout.version(SHA).join("libvellum.dylib")).unwrap(),
        library
    );
    assert!(files_under(&layout.staging()).is_empty());
}

#[test]
fn a_file_whose_base_is_stored_downloads_only_its_patch() {
    let dir = running_with(Some(&base()));
    let stub = Stub::default();
    stub.answer(&patch_url(), ok(PATCH));

    poll_library(&stub, dir.path());
    assert_eq!(files_asked(&stub), [patch_url()]);
}

#[test]
fn a_wrong_patch_or_base_falls_back_to_the_next_form() {
    let library = library();
    let mut changed_base = base();
    changed_base[5000] ^= 1;
    // A patch that is not zstd, and the right patch over a stored base whose bytes changed. The
    // stub has no `.zst` copy, so the file itself follows.
    for (patch, stored) in [(vec![0x42; 1000], base()), (PATCH.to_vec(), changed_base)] {
        let dir = running_with(Some(&stored));
        let stub = Stub::default();
        stub.answer(&patch_url(), ok(&patch))
            .file(&library, ok(&library));

        poll_library(&stub, dir.path());
        assert_eq!(files_asked(&stub), [patch_url(), file_url(&library)]);
    }
}

#[test]
fn without_the_base_in_the_store_no_patch_is_asked_for() {
    let library = library();
    let dir = running_with(None);
    let stub = Stub::default();
    stub.file(&library, ok(&library));

    poll_library(&stub, dir.path());
    assert_eq!(files_asked(&stub), [file_url(&library)]);
}

#[test]
fn a_patch_cut_short_resumes_where_it_stopped() {
    let dir = running_with(Some(&base()));
    let half = PATCH.len() / 2;
    let stub = Stub::default();
    stub.answer(&patch_url(), ok(&PATCH[..half]))
        .cut(&patch_url())
        .answer(
            &patch_url(),
            Answer {
                status: 206,
                etag: None,
                body: PATCH[half..].to_vec(),
            },
        );

    poll_library(&stub, dir.path());
    let froms: Vec<u64> = stub
        .seen()
        .iter()
        .skip(2)
        .map(|&(_, _, from)| from)
        .collect();
    assert_eq!(files_asked(&stub), [patch_url(), patch_url()]);
    assert_eq!(froms, [0, half as u64]);
}
