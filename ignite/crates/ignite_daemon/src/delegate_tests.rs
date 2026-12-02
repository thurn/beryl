use ignite_core::ids::{CloudSessionId, TicketId};
use ignite_core::protocol::delegation::decode;
use std::cell::RefCell;

use super::*;

/// A configuration whose delegate `video` runs `program` and sends `.jpg` files from `root`,
/// parsed from `ignite.toml` text as a machine reads it.
fn config(program: &[String], root: &Path) -> Config {
    let program = serde_json::to_string(program).unwrap();
    let root = serde_json::to_string(&root.display().to_string()).unwrap();
    let text = format!(
        r#"
        [repository]
        remote = "origin"
        staging = "staging"
        master = "master"
        trees = "trees"
        checks = "checks"
        [hub]
        url = "http://localhost:1"
        project = "test"
        [gate]
        threshold = 0.01
        cap = 10
        [capabilities]
        recordings = "the recordings"
        [pool.cloud]
        launcher = "mac"
        environment = "env_1"
        repository = "https://example.com/repository"
        launch_tier = "haiku"
        [pool.cloud.delegates.video]
        capability = "recordings"
        program = {program}
        root_default = {root}
        extensions = ["jpg"]
        verbs = {{ film = ["--span"], find = [] }}
        "#
    );
    Config::parse("ignite.toml", &text).unwrap()
}

fn runner(config: Config, repo: &Path) -> Runner {
    Runner {
        config,
        repo: repo.to_path_buf(),
        machine: "mac".to_owned(),
        // `root_default` is absolute in these tests, so the home folder is never used.
        home: PathBuf::from("/nonexistent-home"),
        lookup: |_| None,
    }
}

fn job(args: &[&str]) -> DelegationJob {
    DelegationJob {
        id: "d1-1".to_owned(),
        name: "video".to_owned(),
        args: args.iter().map(|s| (*s).to_owned()).collect(),
        ticket: TicketId::new("T1").unwrap(),
        session: CloudSessionId::new("cse_aaaaaaaaaaaaaaaaaaaa").unwrap(),
    }
}

fn result(body: &[u8]) -> DelegationResult {
    decode(body).unwrap().0
}

#[test]
fn a_machine_runs_only_the_delegates_whose_capability_it_offers() {
    let dir = ignite_core::test_files::temp_dir();
    let mut config = config(&["true".to_owned()], &dir);
    assert_eq!(served(&config, "mac"), vec!["video".to_owned()]);
    config.machine.insert(
        "pc".to_owned(),
        ignite_core::config::Machine {
            lacks: vec!["recordings".to_owned()],
            ..ignite_core::config::Machine::default()
        },
    );
    assert!(served(&config, "pc").is_empty());
}

#[test]
fn arguments_outside_the_allowlist_are_refused_before_anything_runs() {
    let dir = tempdir("refused");
    let marker = dir.join("ran");
    // A program that would leave a file behind if it ran.
    let program = vec![
        "sh".to_owned(),
        "-c".to_owned(),
        format!("touch {}", marker.display()),
        "sh".to_owned(),
    ];
    let runner = runner(config(&program, &dir), &dir);
    for args in [
        &["index", "abc"][..],
        &["film", "abc", "--force"],
        &["find", "/etc/passwd"],
    ] {
        let refused = result(&runner.run(&job(args)));
        assert!(refused.error.is_some(), "{args:?}");
        assert_eq!(refused.exit, None);
        assert_eq!(refused.machine, "mac");
    }
    let mut other = job(&["find", "abc"]);
    other.name = "shell".to_owned();
    let unknown = result(&runner.run(&other)).error.unwrap();
    assert!(unknown.contains("not a delegate"), "{unknown}");
    assert!(!marker.exists(), "nothing ran");
}

#[cfg(unix)]
#[test]
fn a_command_sends_back_the_files_it_printed_from_its_root_only() {
    let root = tempdir("root");
    std::fs::create_dir_all(root.join("abc/film")).unwrap();
    std::fs::write(root.join("abc/film/x.jpg"), b"jpeg").unwrap();
    std::fs::write(root.join("abc/film/y.mp4"), b"video").unwrap();
    let outside = tempdir("outside").join("z.jpg");
    std::fs::write(&outside, b"secret").unwrap();
    let film = root.join("abc/film/x.jpg");
    let script = format!(
        "echo \"$@\"; echo {film}; echo {film}:; echo {}; echo {}; echo oops >&2; exit 3",
        root.join("abc/film/y.mp4").display(),
        outside.display(),
        film = film.display(),
    );
    let program = vec!["sh".to_owned(), "-c".to_owned(), script, "sh".to_owned()];
    let runner = runner(config(&program, &root), &root);
    let body = runner.run(&job(&["film", "abc", "--span", "2"]));
    let (sent, contents) = decode(&body).unwrap();
    assert_eq!(sent.exit, Some(3));
    assert_eq!(sent.stderr, "oops\n");
    assert!(
        sent.stdout.starts_with("film abc --span 2\n"),
        "{}",
        sent.stdout
    );
    let paths: Vec<&str> = sent.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, vec!["abc/film/x.jpg"], "no video, nothing outside");
    assert_eq!(contents, vec![&b"jpeg"[..]]);

    // The session saves it under its own root and prints where.
    let local = tempdir("local");
    let finished = session::save(&body, &local).unwrap();
    let saved = local.join("abc").join("film").join("x.jpg");
    assert_eq!(finished.saved, vec![saved.clone()]);
    assert_eq!(std::fs::read(&saved).unwrap(), b"jpeg");
    let stdout = finished.stdout();
    assert!(
        stdout.contains(&format!("{}\n", saved.display())),
        "{stdout}"
    );
    assert!(!stdout.contains(&film.display().to_string()), "{stdout}");
}

#[test]
fn a_round_takes_one_command_and_sends_its_result() {
    struct Fake {
        job: RefCell<Option<DelegationJob>>,
        asked: RefCell<Vec<Vec<String>>>,
        sent: RefCell<Vec<(String, Vec<u8>)>>,
    }
    impl DelegateHub for Fake {
        fn next(&self, ask: &DelegationAsk) -> Result<Option<DelegationJob>> {
            self.asked.borrow_mut().push(ask.names.clone());
            Ok(self.job.borrow_mut().take())
        }
        fn finish(&self, id: &str, body: &[u8]) -> Result<()> {
            self.sent.borrow_mut().push((id.to_owned(), body.to_vec()));
            Ok(())
        }
    }
    let dir = tempdir("round");
    let runner = runner(config(&["true".to_owned()], &dir), &dir);
    let hub = Fake {
        job: RefCell::new(Some(job(&["index", "abc"]))),
        asked: RefCell::new(Vec::new()),
        sent: RefCell::new(Vec::new()),
    };
    assert!(runner.round(&hub).unwrap());
    assert!(!runner.round(&hub).unwrap(), "nothing left");
    assert_eq!(hub.asked.borrow()[0], vec!["video".to_owned()]);
    let sent = hub.sent.borrow();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "d1-1");
    assert!(result(&sent[0].1).error.is_some());
}

fn tempdir(name: &str) -> PathBuf {
    let dir = ignite_core::test_files::temp_dir().join(format!(
        "ignite-delegate-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
