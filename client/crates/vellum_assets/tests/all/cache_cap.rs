use std::fs::{self, File};
use std::path::Path;
use std::time::{Duration, SystemTime};

use vellum_art::{ArtCache, Fetch, Origins};
use vellum_assets::cache_cap::{KEEP_RATIO, TrimReport, trim};

use crate::test_scans::Scratch;

fn write_file(path: &Path, bytes: u64, modified: SystemTime) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let file = File::create(path).unwrap();
    file.set_len(bytes).unwrap();
    file.set_modified(modified).unwrap();
}

#[test]
fn trims_oldest_first_until_strictly_below_the_target() {
    let dir = Scratch::new("trim-oldest");
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    let files = [
        ("v1/oldest.face", 20),
        ("v2/older.face", 30),
        ("v2/old.face", 20),
        ("v2/newest.face", 70),
    ];
    for (index, (name, bytes)) in files.iter().enumerate() {
        write_file(
            &dir.0.join(name),
            *bytes,
            old + Duration::from_hours(index as u64),
        );
    }
    assert_eq!(
        trim(&dir.0, 100, KEEP_RATIO),
        TrimReport {
            bytes_before: 140,
            bytes_after: 70,
            files_removed: 3,
        }
    );
    for (index, (name, _)) in files.iter().enumerate() {
        assert_eq!(dir.0.join(name).is_file(), index == 3, "{name}");
    }
}

#[test]
fn leaves_a_cache_at_or_below_the_cap_alone() {
    let dir = Scratch::new("trim-under-cap");
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    let file = dir.0.join("cached.face");
    write_file(&file, 100, old);
    for cap in [100, 105] {
        assert_eq!(
            trim(&dir.0, cap, KEEP_RATIO),
            TrimReport {
                bytes_before: 100,
                bytes_after: 100,
                files_removed: 0,
            }
        );
        assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), old);
    }
}

#[test]
fn a_scan_hit_refreshes_an_old_file_and_keeps_it_through_a_trim() {
    const SCAN: &str = "/large/front/a/b/ab000000-0000-0000-0000-000000000001.jpg";
    let dir = Scratch::new("trim-touched");
    let old = SystemTime::now() - Duration::from_hours(72);
    let scan = dir.0.join(&SCAN[1..]);
    let unused = dir.0.join("unused.jpg");
    let ledger = dir.0.join("missing.json");
    let partial = scan.with_extension("jpg.123.part");
    write_file(&scan, 70, old);
    write_file(&unused, 40, old + Duration::from_hours(24));
    write_file(&partial, 200, old);
    fs::write(&ledger, b"{}").unwrap();

    let cache = ArtCache::new(dir.0.clone(), Origins::NOWHERE);
    let hit = || assert!(matches!(cache.request(SCAN), Ok(Fetch::Cached(path)) if path == scan));
    let modified = || fs::metadata(&scan).unwrap().modified().unwrap();
    hit();
    assert!(modified() > old + Duration::from_hours(24));

    assert_eq!(
        trim(&dir.0, 100, KEEP_RATIO),
        TrimReport {
            bytes_before: 110,
            bytes_after: 70,
            files_removed: 1,
        }
    );
    assert!(scan.is_file());
    assert!(ledger.is_file());
    assert!(partial.is_file());
    assert!(!unused.exists());

    let recent = SystemTime::now() - Duration::from_hours(12);
    File::options()
        .write(true)
        .open(&scan)
        .unwrap()
        .set_modified(recent)
        .unwrap();
    let recent = modified();
    hit();
    assert_eq!(modified(), recent);
}
