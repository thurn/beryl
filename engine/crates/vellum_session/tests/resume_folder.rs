//! Resuming at launch from a replay folder that holds saved games which cannot be restored:
//! they are moved aside, never deleted, and the next older unfinished game is resumed.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use vellum_cards::CARDS;
use vellum_session::replay::FORMAT_VERSION;
use vellum_session::{
    PlayerView, Resumed, Sessions, Status, StopsSetting, check_resume, fault, newest_save,
};

use crate::sessions::{answer, only_replay, start, to_decision};

/// The text of a saved game that ended, and of one stopped at the human's decision, with the
/// view it stopped at.
fn saved_games() -> (String, String, PlayerView) {
    let dir = tempfile::tempdir().unwrap();
    let (sent, views) = channel();
    let sessions = Sessions::new(&CARDS, Some(dir.path().to_owned()), move |u| {
        sent.send(u).unwrap();
    });
    let session = sessions
        .start_game(&start(4, StopsSetting::SMART), None)
        .unwrap();
    let view = to_decision(&views);
    answer(&sessions, &views, view, 3);
    sessions.concede(session).unwrap();
    assert!(matches!(to_decision(&views).status, Status::Over { .. }));
    sessions.close();
    let over = std::fs::read_to_string(only_replay(dir.path())).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let (sent, views) = channel();
    let sessions = Sessions::new(&CARDS, Some(dir.path().to_owned()), move |u| {
        sent.send(u).unwrap();
    });
    sessions
        .start_game(&start(3, StopsSetting::EXACT), None)
        .unwrap();
    let view = to_decision(&views);
    let stopped = answer(&sessions, &views, view, 5).pop().unwrap();
    // The app quits at the human's decision.
    sessions.close();
    let unfinished = std::fs::read_to_string(only_replay(dir.path())).unwrap();
    (over, unfinished, stopped)
}

/// Every file under `dir`, by its path relative to `dir`, sorted.
fn files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![dir.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                found.push(path.strip_prefix(dir).unwrap().to_owned());
            }
        }
    }
    found.sort();
    found
}

#[test]
fn unreadable_saves_are_moved_aside_and_an_older_unfinished_game_resumes() {
    let (over, unfinished, stopped) = saved_games();
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    // From oldest to newest.
    std::fs::write(dir.join("1000-1.json"), &over).unwrap();
    std::fs::write(dir.join("2000-2.json"), &unfinished).unwrap();
    std::fs::write(dir.join("3000-3.json"), &unfinished[..unfinished.len() / 2]).unwrap();
    std::fs::write(dir.join("4000-4.json"), &unfinished).unwrap();
    std::fs::create_dir(dir.join("unreadable")).unwrap();
    std::fs::write(
        dir.join("unreadable/4000-4.json"),
        b"an earlier unreadable save",
    )
    .unwrap();
    let version = format!("\"formatVersion\":{FORMAT_VERSION}");
    assert!(unfinished.contains(&version), "{version}");
    let newer = format!("\"formatVersion\":{}", FORMAT_VERSION + 1);
    let newer_file = unfinished.replace(&version, &newer);
    std::fs::write(dir.join("5000-5.json"), &newer_file).unwrap();
    fault::panic_on_replay(&dir.join("4000-4.json"));

    let (sent, views) = channel();
    let sessions = Sessions::new(&CARDS, Some(dir.to_owned()), move |u| sent.send(u).unwrap());
    let resumed = sessions.resume_latest();
    assert!(resumed.session.is_some(), "{resumed:?}");
    assert_eq!(resumed.moved_aside, 2);
    assert_eq!(
        to_decision(&views),
        stopped,
        "the older unfinished game resumes"
    );
    sessions.close();
    assert_eq!(
        files(dir),
        [
            "1000-1.json",
            "2000-2.json",
            "5000-5.json",
            "unreadable/3000-3.json",
            "unreadable/4000-4.json",
            "unreadable/4000-4.json.1",
        ]
        .map(PathBuf::from),
        "the truncated and panicking files are moved aside, the newer one left, none deleted"
    );
    // An older build refuses a save a newer one wrote and leaves it as it was, so that the
    // game resumes once a build that reads its format runs again.
    assert_eq!(
        std::fs::read_to_string(dir.join("5000-5.json")).unwrap(),
        newer_file,
        "the newer save's bytes are unchanged"
    );
    assert_eq!(
        std::fs::read(dir.join("unreadable/4000-4.json")).unwrap(),
        b"an earlier unreadable save"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("unreadable/4000-4.json.1")).unwrap(),
        unfinished
    );
}

#[test]
fn a_panic_starting_a_resumed_game_leaves_other_saves_resumable() {
    let (_, unfinished, stopped) = saved_games();
    let dir = tempfile::tempdir().unwrap();
    let older = dir.path().join("1000-1.json");
    let newer = dir.path().join("2000-2.json");
    std::fs::write(&older, &unfinished).unwrap();
    std::fs::write(&newer, &unfinished).unwrap();
    let (send, views) = channel();
    let panic_for = newer.clone();
    let sessions = Sessions::new(&CARDS, Some(dir.path().to_owned()), move |u| {
        send.send(u).unwrap();
    })
    .with_started(move |_, path, _| {
        assert_ne!(
            path,
            Some(panic_for.as_path()),
            "a panic during session startup"
        );
    });

    let resumed = sessions.resume_latest();
    assert!(resumed.session.is_some());
    assert_eq!(resumed.moved_aside, 1);
    let view = to_decision(&views);
    let (Status::Deciding { decision }, Status::Deciding { decision: saved }) =
        (view.status, stopped.status)
    else {
        panic!("the older game should resume at its saved decision");
    };
    assert_eq!(decision.id.seq, saved.id.seq);
    assert_eq!(decision.candidates, saved.candidates);
    sessions.close();
    assert_eq!(
        std::fs::read_to_string(dir.path().join("unreadable/2000-2.json")).unwrap(),
        unfinished
    );
    assert!(!newer.exists());
}

#[test]
fn a_finished_newest_game_stops_the_search() {
    let (over, unfinished, _) = saved_games();
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    std::fs::write(dir.join("1000-1.json"), &unfinished).unwrap();
    std::fs::write(dir.join("2000-2.json"), &over).unwrap();
    let sessions = Sessions::new(&CARDS, Some(dir.to_owned()), |_| {});
    assert_eq!(sessions.resume_latest(), Resumed::default());
    assert_eq!(sessions.current(), None);
    sessions.close();
    assert_eq!(
        files(dir),
        ["1000-1.json", "2000-2.json"].map(PathBuf::from),
        "nothing is moved"
    );
}

#[test]
fn dropping_sessions_before_the_resumed_view_leaves_the_save_untouched() {
    const HANG: Duration = Duration::from_secs(120);
    let (_, mut unfinished, _) = saved_games();
    // Keep the save valid but distinguish it from the game thread's reserialization.
    unfinished.push('\n');
    let dir = tempfile::tempdir().unwrap();
    let replay = dir.path().join("1000-1.json");
    std::fs::write(&replay, &unfinished).unwrap();

    let (release, released) = channel();
    fault::before_next_game_plays(move || released.recv_timeout(HANG).unwrap());
    let (sent, views) = channel();
    let sessions = Sessions::new(&CARDS, Some(dir.path().to_owned()), move |u| {
        sent.send(u).unwrap();
    });
    assert!(sessions.resume_latest().session.is_some());
    drop(sessions);
    release.send(()).unwrap();

    // The game drops its writer before the callback. A disconnected channel means the
    // writer has stopped and the detached game sent no view.
    assert_eq!(
        views.recv_timeout(HANG),
        Err(RecvTimeoutError::Disconnected)
    );
    assert!(
        std::fs::read_to_string(replay).unwrap() == unfinished,
        "the detached game rewrote the replay after Sessions was dropped"
    );
}

#[test]
fn truncated_replays_and_leftover_partials_never_panic_or_delete_files() {
    let (_, older_good, _) = saved_games();
    let scratch = tempfile::tempdir().unwrap();
    let record_dir = scratch.path().join("record");
    let (sent, views) = channel();
    let sessions = Sessions::new(&CARDS, Some(record_dir.clone()), move |u| {
        sent.send(u).unwrap();
    });
    sessions
        .start_game(&start(11, StopsSetting::SMART), None)
        .unwrap();
    let view = to_decision(&views);
    answer(&sessions, &views, view, 8);
    drop(sessions);
    let bytes = std::fs::read(only_replay(&record_dir)).unwrap();

    // Every byte length when the file is small; otherwise every 7th byte, every JSON token
    // boundary, and the last 64 bytes.
    let mut lengths: Vec<usize> = if bytes.len() <= 8192 {
        (0..=bytes.len()).collect()
    } else {
        (0..=bytes.len())
            .filter(|&i| {
                i % 7 == 0
                    || i + 64 >= bytes.len()
                    || (i > 0
                        && matches!(
                            bytes[i - 1],
                            b'{' | b'}' | b'[' | b']' | b':' | b',' | b'"' | b' ' | b'\n' | b'\t'
                        ))
            })
            .collect()
    };
    if *lengths.last().unwrap() != bytes.len() {
        lengths.push(bytes.len());
    }

    for len in lengths {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        std::fs::write(dir.join("2000-2.json"), &bytes[..len]).unwrap();

        let sessions = Sessions::new(&CARDS, Some(dir.to_owned()), |_| {}).on_calling_thread();
        let resumed = sessions.resume_latest();
        sessions.close();
        if len < bytes.len() {
            assert_eq!(resumed.session, None, "truncated at {len} bytes");
            assert_eq!(resumed.moved_aside, 1, "truncated at {len} bytes");
            assert_eq!(
                files(dir),
                [PathBuf::from("unreadable/2000-2.json")],
                "truncated at {len} bytes"
            );
        } else {
            assert!(resumed.session.is_some(), "full replay resumes");
            assert_eq!(resumed.moved_aside, 0);
            assert_eq!(files(dir), [PathBuf::from("2000-2.json")]);
        }
    }

    for prefix in [0, 1, bytes.len() / 2, bytes.len() - 1, bytes.len()] {
        let folder = tempfile::tempdir().unwrap();
        let only_partial = folder.path().join("only-partial");
        std::fs::create_dir_all(&only_partial).unwrap();
        std::fs::write(only_partial.join("2000-2.partial"), &bytes[..prefix]).unwrap();
        let sessions = Sessions::new(&CARDS, Some(only_partial.clone()), |_| {});
        assert_eq!(sessions.resume_latest(), Resumed::default());
        drop(sessions);
        assert_eq!(files(&only_partial), [PathBuf::from("2000-2.partial")]);

        let beside_good = folder.path().join("beside-good");
        std::fs::create_dir_all(&beside_good).unwrap();
        std::fs::write(beside_good.join("1000-1.json"), &older_good).unwrap();
        std::fs::write(beside_good.join("2000-2.partial"), &bytes[..prefix]).unwrap();
        let (sent, views) = channel();
        let sessions = Sessions::new(&CARDS, Some(beside_good.clone()), move |view| {
            sent.send(view).unwrap();
        });
        let resumed = sessions.resume_latest();
        assert!(resumed.session.is_some(), "older good game resumes");
        to_decision(&views);
        sessions.close();
        assert_eq!(resumed.moved_aside, 0);
        assert_eq!(
            files(&beside_good),
            ["1000-1.json", "2000-2.partial"].map(PathBuf::from)
        );
    }
}

#[test]
fn a_resume_check_passes_only_a_save_this_build_replays_as_played() {
    let (_, unfinished, _) = saved_games();
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    let save = |name: &str, text: &str| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path
    };
    let played = save("2000-2.json", &unfinished);
    assert_eq!(check_resume(&CARDS, &played), Ok(()));

    let truncated = save("3000-3.json", &unfinished[..unfinished.len() / 2]);
    assert!(check_resume(&CARDS, &truncated).is_err());
    let panicking = save("4000-4.json", &unfinished);
    fault::panic_on_replay(&panicking);
    let panicked = check_resume(&CARDS, &panicking).unwrap_err();
    assert!(panicked.contains("panicked"), "{panicked}");
    // A turn's board that differs from the record would be rebuilt by a resume, which makes
    // the player play part of the turn again, so the check refuses it.
    let life = "\"life\":20";
    assert!(
        unfinished.contains(life),
        "the save records each turn's life"
    );
    let diverged = save("5000-5.json", &unfinished.replacen(life, "\"life\":19", 1));
    assert!(check_resume(&CARDS, &diverged).is_err());

    assert_eq!(newest_save(dir), Some(diverged.clone()));
    assert_eq!(
        std::fs::read_to_string(&played).unwrap(),
        unfinished,
        "the check writes nothing"
    );
    assert_eq!(
        files(dir),
        ["2000-2.json", "3000-3.json", "4000-4.json", "5000-5.json"].map(PathBuf::from),
        "the check moves nothing aside"
    );
}
