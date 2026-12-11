use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};

use ignite_core::fakes::FakeGit;

use super::*;

pub(super) fn tempdir(name: &str) -> PathBuf {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let dir = ignite_core::test_files::temp_dir().join(format!(
        "ignite-update-{}-{}-{name}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub(super) fn commit(hex: &str) -> Commit {
    Commit::new(hex).unwrap()
}

/// Writes a file, as stand-in for a built `ignite`. The install handoff and PATH tests
/// run it as a shell script on macOS.
pub(super) fn script(path: &Path, body: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    // On POSIX, running a script directly requires executable mode bits.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

pub(super) struct FakeBuilder {
    pub(super) out: PathBuf,
    pub(super) built: RefCell<Vec<Commit>>,
}

impl Builder for FakeBuilder {
    fn build(&self, commit: &Commit) -> Result<PathBuf> {
        self.built.borrow_mut().push(commit.clone());
        script(&self.out, &format!("# built from {commit}\nexit 0"));
        Ok(self.out.clone())
    }
}

#[derive(Default)]
struct FakeRestart {
    started: RefCell<Vec<(PathBuf, Vec<String>)>>,
}

impl Restart for FakeRestart {
    fn restart(&self, executable: &Path, args: &[String]) -> io::Result<()> {
        self.started
            .borrow_mut()
            .push((executable.to_owned(), args.to_vec()));
        Ok(())
    }
}

#[test]
fn an_update_leaves_running_supervisors_on_the_old_executable() {
    let home = tempdir("update");
    let store = ExecutableStore::new(home.join("bin"));
    let old = commit("aaaaaaa");
    let new = commit("bbbbbbb");

    // A supervisor started from the old executable is still running a command.
    let old_exe = store.path(&old);
    std::fs::create_dir_all(old_exe.parent().unwrap()).unwrap();
    std::fs::copy(std::env::current_exe().unwrap(), &old_exe).unwrap();
    store.point_current_at(&old).unwrap();
    let before = std::fs::read(&old_exe).unwrap();
    let mut supervisor = crate::test_process::hold_stdin(&old_exe).spawn().unwrap();

    let git = FakeGit::default();
    git.set_tip("master", new.clone());
    git.set_changed(
        &old,
        &new,
        &["ignite/crates/ignite_daemon/src/update.rs", "rust/x.rs"],
    );
    let builder = FakeBuilder {
        out: home.join("build").join("ignite"),
        built: RefCell::default(),
    };
    let updater = Updater {
        git: &git,
        builder: &builder,
        store: &store,
        master: "master",
        source: "ignite",
    };
    let UpdateCheck::Ready {
        from,
        to,
        executable,
    } = updater.check(&old).unwrap()
    else {
        panic!("an ignite change must produce a new executable");
    };
    let restart = FakeRestart::default();
    let error = restart_into(&restart, &executable);

    assert_eq!((from, to.clone()), (old.clone(), new.clone()));
    assert_eq!(executable, store.path(&new));
    assert_eq!(*builder.built.borrow(), std::slice::from_ref(&new));
    // The new daemon is started from the new executable, which is what the service links to.
    assert_eq!(
        *restart.started.borrow(),
        [(store.path(&new), vec!["daemon".to_owned()])]
    );
    assert_eq!(error.to_string(), "restarted");
    assert_eq!(
        ExecutableStore::version_of(&store.current_link()),
        Some(new)
    );
    // The old executable is byte for byte what it was, and its supervisor still runs.
    assert_eq!(std::fs::read(&old_exe).unwrap(), before);
    assert!(
        supervisor.try_wait().unwrap().is_none(),
        "the supervisor was stopped"
    );
    drop(supervisor.stdin.take());
    assert!(supervisor.wait().unwrap().success());
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_release_without_ignite_changes_builds_nothing() {
    let home = tempdir("unchanged");
    let store = ExecutableStore::new(home.join("bin"));
    let (old, new) = (commit("aaaaaaa"), commit("bbbbbbb"));
    let git = FakeGit::default();
    git.set_tip("master", new.clone());
    git.set_changed(&old, &new, &["rust/x.rs", "ignitefile.txt"]);
    let builder = FakeBuilder {
        out: home.join("build"),
        built: RefCell::default(),
    };
    let updater = Updater {
        git: &git,
        builder: &builder,
        store: &store,
        master: "master",
        source: "ignite",
    };
    assert_eq!(
        updater.check(&old).unwrap(),
        UpdateCheck::NotNeeded { tip: new }
    );
    assert_eq!(
        updater.check(&commit("bbbbbbb")).unwrap(),
        UpdateCheck::UpToDate
    );
    assert!(builder.built.borrow().is_empty());
}

#[test]
fn storing_a_commit_twice_keeps_the_first_file() {
    let home = tempdir("store");
    let store = ExecutableStore::new(home.join("bin"));
    let c = commit("ccccccc");
    script(&home.join("one"), "echo one");
    script(&home.join("two"), "echo two");
    let path = store.store(&c, &home.join("one")).unwrap();
    let again = store.store(&c, &home.join("two")).unwrap();
    assert_eq!(path, again);
    assert!(std::fs::read_to_string(path).unwrap().contains("echo one"));
}

#[test]
fn a_daemon_on_another_version_drains_then_updates() {
    let own = commit("aaaaaaa");
    assert_eq!(version_action(&own, "aaaaaaa", 3), VersionAction::Current);
    assert_eq!(version_action(&own, "bbbbbbb", 3), VersionAction::Drain);
    assert_eq!(version_action(&own, "bbbbbbb", 0), VersionAction::UpdateNow);
    assert!(VersionAction::Current.may_ask_for_work());
    assert!(!VersionAction::Drain.may_ask_for_work());
    assert!(!VersionAction::UpdateNow.may_ask_for_work());
}

#[test]
fn a_release_tip_that_does_not_contain_the_running_commit_is_not_an_update() {
    let home = tempdir("ahead");
    let store = ExecutableStore::new(home.join("bin"));
    let (running, tip) = (commit("ccccccc"), commit("ddddddd"));
    let git = FakeGit::default();
    git.set_tip("master", tip.clone());
    git.set_changed(
        &running,
        &tip,
        &["ignite/crates/ignite_daemon/src/update.rs"],
    );
    git.set_not_ancestor(&running, &tip);
    let builder = FakeBuilder {
        out: home.join("build"),
        built: RefCell::default(),
    };
    let updater = Updater {
        git: &git,
        builder: &builder,
        store: &store,
        master: "master",
        source: "ignite",
    };
    assert_eq!(updater.check(&running).unwrap(), UpdateCheck::Ahead { tip });
    assert!(builder.built.borrow().is_empty());
}

#[test]
fn a_release_tip_that_holds_a_rebased_copy_of_the_running_commit_is_not_ahead() {
    // The daemon runs a commit pushed to the release branch by hand. The landing of the same
    // ticket rebased it, and the release branch now holds the rebased copy: the tip does not
    // contain the running commit but holds its changes.
    let home = tempdir("copy");
    let store = ExecutableStore::new(home.join("bin"));
    let (running, copy, later) = (commit("ccccccc"), commit("ddddddd"), commit("eeeeeee"));
    let git = FakeGit::default();
    git.set_not_ancestor(&running, &copy);
    git.set_not_ancestor(&running, &later);
    git.set_holds(&copy, &running);
    git.set_holds(&later, &running);
    git.set_changed(&running, &later, &["ignite/crates/ignite_core/src/x.rs"]);
    let builder = FakeBuilder {
        out: home.join("build"),
        built: RefCell::default(),
    };
    let updater = Updater {
        git: &git,
        builder: &builder,
        store: &store,
        master: "master",
        source: "ignite",
    };
    // The copy changes nothing under Ignite's source, so the daemon stays as it is.
    git.set_tip("master", copy.clone());
    assert_eq!(
        updater.plan(&running).unwrap(),
        Plan::Done(UpdateCheck::NotNeeded { tip: copy })
    );
    // A later release with more changes is built, not refused as a downgrade.
    git.set_tip("master", later.clone());
    assert_eq!(updater.plan(&running).unwrap(), Plan::Build(later));
}

#[test]
fn planning_a_release_builds_nothing_and_installing_a_finished_build_activates_it() {
    let home = tempdir("plan");
    let store = ExecutableStore::new(home.join("bin"));
    let (old, new) = (commit("aaaaaaa"), commit("bbbbbbb"));
    let git = FakeGit::default();
    git.set_tip("master", new.clone());
    git.set_changed(&old, &new, &["ignite/crates/ignite_core/src/x.rs"]);
    let builder = FakeBuilder {
        out: home.join("build"),
        built: RefCell::default(),
    };
    let updater = Updater {
        git: &git,
        builder: &builder,
        store: &store,
        master: "master",
        source: "ignite",
    };
    assert_eq!(updater.plan(&old).unwrap(), Plan::Build(new.clone()));
    assert!(builder.built.borrow().is_empty());
    assert!(!store.has(&new));

    // A build made elsewhere is stored under its commit and becomes the current release.
    script(&home.join("elsewhere"), "# built elsewhere");
    let UpdateCheck::Ready { executable, .. } = updater
        .install(&old, &new, &home.join("elsewhere"))
        .unwrap()
    else {
        panic!("a finished build must be ready");
    };
    assert_eq!(executable, store.path(&new));
    assert_eq!(
        ExecutableStore::version_of(&store.current_link()),
        Some(new)
    );
    assert!(builder.built.borrow().is_empty());
}
