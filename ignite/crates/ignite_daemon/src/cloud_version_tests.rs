use std::path::Path;
use std::process::Command;

use super::*;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "T")
        .env("GIT_AUTHOR_EMAIL", "t@example.invalid")
        .env("GIT_COMMITTER_NAME", "T")
        .env("GIT_COMMITTER_EMAIL", "t@example.invalid")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn commit(dir: &Path, file: &str) -> Commit {
    let path = dir.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, file).unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", file]);
    Commit::new(git(dir, &["rev-parse", "HEAD"])).unwrap()
}

/// A change to Ignite's source on the release branch after the executable's commit makes it
/// behind; a change elsewhere does not.
#[test]
fn only_a_newer_change_to_ignite_makes_the_executable_behind() {
    let dir = ignite_core::test_files::temp_dir()
        .join(format!("ignite-cloud-version-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "master"]);
    let built = commit(&dir, "ignite/a.rs");
    let elsewhere = commit(&dir, "engine/b.rs");
    let set_release = |at: &Commit| {
        git(
            &dir,
            &["update-ref", "refs/remotes/origin/master", at.as_str()],
        );
    };
    set_release(&elsewhere);
    assert_eq!(
        compare(&dir, "origin", "master", Some(&built)).unwrap(),
        Version::Current
    );
    assert_eq!(
        compare(&dir, "origin", "master", None).unwrap(),
        Version::Unknown
    );
    let newer = commit(&dir, "ignite/c.rs");
    let tip = commit(&dir, "engine/d.rs");
    set_release(&tip);
    assert_eq!(
        compare(&dir, "origin", "master", Some(&built)).unwrap(),
        Version::Behind {
            newest: newer.clone(),
            master: tip.clone()
        }
    );
    assert_eq!(
        compare(&dir, "origin", "master", Some(&tip)).unwrap(),
        Version::Current
    );
    let _ = std::fs::remove_dir_all(&dir);
}
