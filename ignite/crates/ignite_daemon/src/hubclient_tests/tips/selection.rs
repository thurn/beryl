use std::sync::Mutex;

use ignite_core::config::Os;
use ignite_core::ids::{Commit, InputHash};
use ignite_core::protocol::hub::{CHECK_PAGE_BYTES, ResultKey};
use ignite_core::time::Timestamp;
use ignite_core::tipround::{
    PortableTipBudget, TIP_SELECTION_PAGE_SIZE, TipSelection, TipSelectionUpdate,
};
use ignite_core::traits::Hub;
use ignite_hub::routes::{Request, checks};
use ignite_store::hub::{self, tip_coverage};

use super::FakeHttpHub;

fn key(i: usize, platform: Option<Os>) -> ResultKey {
    ResultKey {
        check: format!("unit:k{}", i % 3).parse().unwrap(),
        hash: InputHash::new(format!("{i:064x}")).unwrap(),
        platform,
    }
}

#[test]
fn a_selection_read_keeps_its_original_partitions_and_exact_keys() {
    let mut conn = hub::open_in_memory().unwrap();
    let commit = Commit::new("abcd").unwrap();
    let portable = PortableTipBudget {
        after: (0..TIP_SELECTION_PAGE_SIZE + 2)
            .rev()
            .map(|i| key(i, None))
            .collect(),
        billions: 17.625,
    };
    let windows: Vec<_> = (0..=TIP_SELECTION_PAGE_SIZE)
        .map(|i| key(i, Some(Os::Windows)))
        .collect();
    assert!(
        tip_coverage::update_selection(
            &mut conn,
            &TipSelectionUpdate {
                commit: commit.clone(),
                portable: Some(portable.clone()),
                platform: Some(Os::Macos),
                native_after: Vec::new(),
            },
        )
        .unwrap()
    );
    assert!(
        tip_coverage::update_selection(
            &mut conn,
            &TipSelectionUpdate {
                commit: commit.clone(),
                portable: None,
                platform: Some(Os::Windows),
                native_after: windows.clone(),
            },
        )
        .unwrap()
    );
    let linux = vec![key(9, Some(Os::Linux))];
    let late = TipSelectionUpdate {
        commit: commit.clone(),
        portable: None,
        platform: Some(Os::Linux),
        native_after: linux.clone(),
    };

    let state = Mutex::new((conn, Some(late)));
    let server = FakeHttpHub::start(move |method, target, _| {
        let (path, query) = target.split_once('?').unwrap();
        let request = Request {
            method: method.to_owned(),
            path: path.strip_prefix("/test/api").unwrap().to_owned(),
            query: query
                .split('&')
                .map(|pair| {
                    let (key, value) = pair.split_once('=').unwrap();
                    (key.to_owned(), value.to_owned())
                })
                .collect(),
            writer: None,
            body: Vec::new(),
            headers: Vec::new(),
        };
        let mut state = state.lock().unwrap();
        let reply = checks::handle(&mut state.0, &request, Timestamp::EPOCH).unwrap();
        assert_eq!(reply.status, 200);
        assert!(reply.body.len() <= CHECK_PAGE_BYTES);
        if request.path == "/tips/selection/summary"
            && let Some(update) = state.1.take()
        {
            assert!(tip_coverage::update_selection(&mut state.0, &update).unwrap());
        }
        (reply.status, String::from_utf8(reply.body).unwrap())
    });

    let mut expected = TipSelection {
        commit: commit.clone(),
        portable,
        native: [(Os::Macos, Vec::new()), (Os::Windows, windows)].into(),
    };
    let client = server.client();
    assert_eq!(
        client.tip_selection(&commit).unwrap(),
        Some(expected.clone())
    );
    let seen = server.seen();
    assert_eq!(seen.len(), 5);
    assert!(seen[0].url.starts_with("/test/api/tips/selection/summary?"));
    assert!(seen[1].url.ends_with("&partition=portable&offset=0"));
    assert!(seen[2].url.ends_with(&format!(
        "&partition=portable&offset={TIP_SELECTION_PAGE_SIZE}"
    )));
    assert!(seen[3].url.ends_with("&partition=windows&offset=0"));
    assert!(seen[4].url.ends_with(&format!(
        "&partition=windows&offset={TIP_SELECTION_PAGE_SIZE}"
    )));

    expected.native.insert(Os::Linux, linux);
    assert_eq!(client.tip_selection(&commit).unwrap(), Some(expected));
    let seen = server.seen();
    assert_eq!(seen.len(), 11);
    assert!(seen[10].url.ends_with("&partition=linux&offset=0"));
}

#[test]
fn a_selection_read_falls_back_to_the_full_reply_from_an_older_hub() {
    let commit = Commit::new("abcd").unwrap();
    let expected = TipSelection {
        commit: commit.clone(),
        portable: PortableTipBudget {
            after: vec![key(1, None)],
            billions: 3.0,
        },
        native: [(Os::Macos, Vec::new())].into(),
    };
    let full = serde_json::to_string(&expected).unwrap();
    let hub = FakeHttpHub::start(move |method, target, _| {
        assert_eq!(method, "GET");
        match target {
            "/test/api/tips/selection/summary?commit=abcd" => (404, "{}".to_owned()),
            "/test/api/tips/selection?commit=abcd" => (200, full.clone()),
            _ => panic!("unexpected request to {target}"),
        }
    });
    assert_eq!(hub.client().tip_selection(&commit).unwrap(), Some(expected));
    assert_eq!(hub.seen().len(), 2);
}

#[test]
fn a_supported_summary_with_no_selection_needs_no_fallback() {
    let hub = FakeHttpHub::start(|method, target, _| {
        assert_eq!(method, "GET");
        assert_eq!(target, "/test/api/tips/selection/summary?commit=abcd");
        (200, "null".to_owned())
    });
    assert_eq!(
        hub.client()
            .tip_selection(&Commit::new("abcd").unwrap())
            .unwrap(),
        None
    );
    assert_eq!(hub.seen().len(), 1);
}
