//! The journal of a game the player plays: a panic on any thread is written to the journal file
//! in the logs folder with its thread and a backtrace, and a game an agent plays or a resumed
//! replay never gets the player's folders.

use vellum_client::app::journal::{folders_for, open_player_dirs};
use vellum_client::options::Options;
use vellum_shell::{Dirs, Profile};

fn options(arguments: &[&str]) -> Options {
    let arguments: Vec<String> = arguments.iter().map(|a| (*a).to_owned()).collect();
    Options::parse(&arguments, true).expect("the options parse")
}

fn stand_in_folders() -> Option<Dirs> {
    panic!("the player's folders were looked up");
}

#[test]
fn a_panic_on_a_named_thread_is_in_the_journal_file_with_a_backtrace() {
    let base = tempfile::tempdir().expect("a temporary folder");
    let dirs = Dirs::new(base.path(), base.path().join("logs"), Profile::current());
    vellum_session::journal::install_panic_hook();
    open_player_dirs(&dirs);
    let joined = std::thread::Builder::new()
        .name("journal-test-thread".to_owned())
        .spawn(|| panic!("a journal test panic"))
        .expect("the thread starts")
        .join();
    assert!(joined.is_err());
    let text = std::fs::read_to_string(dirs.logs.join("vellum.jsonl")).expect("the journal file");
    let record = text
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|r| r["source"] == "panic")
        .unwrap_or_else(|| panic!("no panic record in {text}"));
    assert_eq!(record["thread"], "journal-test-thread", "{record}");
    assert!(
        record["data"]["backtrace"]
            .as_str()
            .is_some_and(|b| !b.is_empty()),
        "{record}"
    );
}

#[test]
fn agent_replay_and_table_runs_get_no_folders() {
    let base = tempfile::tempdir().expect("a temporary folder");
    let file = base.path().join("saved.json");
    std::fs::write(&file, "{}").expect("the file is written");
    let file = file.to_str().expect("a UTF-8 path");
    for arguments in [
        &["--agent", "random"][..],
        &["--replay", file],
        &["--table", file],
    ] {
        assert!(folders_for(&options(arguments), stand_in_folders).is_none());
    }
}

#[test]
fn a_start_on_a_locked_data_folder_is_already_running_without_a_window() {
    use vellum_client::app::journal::{AlreadyRunning, claim_data_folder};
    let base = tempfile::tempdir().expect("a temporary folder");
    let dirs = Dirs::new(base.path(), base.path().join("logs"), Profile::current());
    let _held = vellum_shell::InstanceLock::acquire(&dirs.data).expect("the folder locks");
    let found = dirs.clone();
    let outcome = claim_data_folder(&options(&[]), move || Some(found));
    assert_eq!(outcome, Err(AlreadyRunning));
    // Runs that use no data folder never look at it.
    assert_eq!(
        claim_data_folder(&options(&["--agent", "random"]), stand_in_folders),
        Ok(())
    );
}
