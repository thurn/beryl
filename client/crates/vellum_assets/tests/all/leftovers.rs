//! `remove_leftovers` removes the folders of old encoder versions and temporary files older than
//! a day from the face cache, and keeps the current version's faces and fresh temporary files.

use std::fs::{self, File};
use std::path::Path;
use std::time::{Duration, SystemTime};

use vellum_assets::{ENCODER_VERSION, remove_leftovers};

fn file(path: &Path, age: Duration) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    File::create(path)
        .unwrap()
        .set_modified(SystemTime::now() - age)
        .unwrap();
}

#[test]
fn old_encoder_folders_and_old_partial_files_go() {
    let dir = std::env::temp_dir().join(format!("vellum-leftovers-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let day = Duration::from_hours(24);
    let current = format!("v{ENCODER_VERSION}");
    file(&dir.join("v0/board/a.face"), Duration::ZERO);
    file(&dir.join(&current).join("a.face"), 30 * day);
    file(&dir.join(&current).join("a.face.part-1-2"), 2 * day);
    file(&dir.join(&current).join("b.partial"), 2 * day);
    file(&dir.join(&current).join("c.face.part-1-3"), Duration::ZERO);

    let removed = remove_leftovers(&dir, SystemTime::now());

    assert_eq!(removed, 3);
    assert!(!dir.join("v0").exists());
    assert!(dir.join(&current).join("a.face").exists());
    assert!(!dir.join(&current).join("a.face.part-1-2").exists());
    assert!(!dir.join(&current).join("b.partial").exists());
    assert!(dir.join(&current).join("c.face.part-1-3").exists());
    let _ = fs::remove_dir_all(&dir);
}
