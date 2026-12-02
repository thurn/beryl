use super::*;
use crate::hubclient::tests::FakeHttpHub;

fn scratch(name: &str) -> PathBuf {
    let dir = ignite_core::test_files::temp_dir().join(format!("cloud-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

const REPLY: &str = r#"{
    "session": "cse_01AbCdEfGhIjKlMnOpQrStUv",
    "ticket": "T1.2",
    "machine": "cloud-cse_01AbCdEfGhIjKlMnOpQrStUv",
    "work_token": "igcw_00ff",
    "work_expires_at": "2026-12-02T00:00:00Z",
    "report_token": "igcr_00ff",
    "report_expires_at": "2026-12-02T02:00:00Z"
}"#;

#[test]
fn the_folder_comes_from_the_environment_or_run() {
    let named = CloudDir::from_env(|name| {
        (name == CLOUD_DIR_VARIABLE).then(|| "/tmp/elsewhere".to_owned())
    });
    assert_eq!(named.file(), Path::new("/tmp/elsewhere/session.json"));
    assert_eq!(
        CloudDir::from_env(|_| None).path,
        Path::new("/run/ignite-cloud")
    );
}

#[test]
fn an_exchanged_session_is_saved_where_only_its_owner_reads_it() {
    let hub = FakeHttpHub::start(|method, url, body| {
        if method == "POST" && url == "/cloud/v1/exchange" && body.contains("\"code\":\"igcx_1\"")
        {
            (200, REPLY.to_owned())
        } else {
            (401, "{}".to_owned())
        }
    });
    let listener = format!("http://127.0.0.1:{}/", hub.port);
    let session = exchange(&listener, " igcx_1\n").unwrap();
    assert_eq!(session.listener, format!("http://127.0.0.1:{}", hub.port));
    assert_eq!(session.tokens.ticket.as_str(), "T1.2");
    assert_eq!(
        session.url("/tickets/T1"),
        format!("http://127.0.0.1:{}/cloud/v1/tickets/T1", hub.port)
    );

    let dir = CloudDir {
        path: scratch("save"),
    };
    assert_eq!(dir.load().unwrap(), None);
    dir.save(&session).unwrap();
    dir.save(&session).unwrap();
    assert_eq!(dir.load().unwrap(), Some(session));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir.file()), 0o600);
        assert_eq!(mode(&dir.path), 0o700);
    }
}

#[test]
fn a_refused_code_says_why_it_may_have_been_refused() {
    let hub = FakeHttpHub::start(|_, _, _| (401, "{}".to_owned()));
    let error = exchange(&format!("http://127.0.0.1:{}", hub.port), "igcx_2").unwrap_err();
    assert!(error.to_string().contains("refused the code"), "{error}");
}

#[test]
fn a_broken_session_file_is_an_error_not_a_missing_session() {
    let dir = CloudDir {
        path: scratch("broken"),
    };
    std::fs::create_dir_all(&dir.path).unwrap();
    std::fs::write(dir.file(), "not json").unwrap();
    assert!(dir.load().is_err());
}
