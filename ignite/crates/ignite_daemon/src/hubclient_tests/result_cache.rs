use ignite_core::config::Os;
use ignite_core::ids::{InputHash, MachineId, RecordId};
use ignite_core::protocol::Outcome;
use ignite_core::protocol::hub::{CachedResult, LookupReply, LookupRequest, ResultKey};
use ignite_core::time::Timestamp;
use ignite_core::traits::Hub;

use super::FakeHttpHub;

#[test]
fn large_lookups_go_in_chunks_and_keep_hits_and_missing_positions() {
    let hash = InputHash::new("a".repeat(64)).unwrap();
    let machine = MachineId::new("m-1").unwrap();
    let keys: Vec<_> = (0..60_000)
        .map(|index| ResultKey {
            check: format!("native:case-{index}").parse().unwrap(),
            hash: hash.clone(),
            platform: Some(if index % 2 == 0 {
                Os::Macos
            } else {
                Os::Windows
            }),
        })
        .collect();
    let expected = LookupReply {
        results: keys
            .iter()
            .enumerate()
            .map(|(index, key)| {
                (index != 30_000).then(|| {
                    let failed = index % 2 == 1;
                    CachedResult {
                        key: key.clone(),
                        outcome: if failed { Outcome::Fail } else { Outcome::Pass },
                        machine: machine.clone(),
                        record: RecordId(index as u64),
                        at: Timestamp::EPOCH,
                        output: failed.then(|| format!("out/{index}.log")),
                    }
                })
            })
            .collect(),
    };
    let reply = expected.clone();
    let hub = FakeHttpHub::start(move |_, _, body| {
        // Answer each chunk with the expected entries for the keys it asked for.
        let asked: LookupRequest = serde_json::from_str(body).unwrap();
        let results = asked
            .keys
            .iter()
            .map(|key| {
                let index = keys_index(key);
                reply.results[index].clone()
            })
            .collect();
        (
            200,
            serde_json::to_string(&LookupReply { results }).unwrap(),
        )
    });
    let found = hub.client().lookup(&keys).unwrap();
    assert_eq!(found.len(), keys.len());
    for (index, (actual, expected)) in found.iter().zip(&expected.results).enumerate() {
        assert_eq!(actual, expected, "result at request index {index}");
    }
    let seen = hub.seen();
    assert!(
        seen.len() > 1,
        "a lookup this large is sent in several requests"
    );
    let mut sent_keys = Vec::new();
    for request in &seen {
        assert_eq!(request.url, "/test/api/results/lookup");
        let sent: LookupRequest = serde_json::from_str(&request.body).unwrap();
        sent_keys.extend(sent.keys);
    }
    assert!(sent_keys == keys, "the request keys must be in order");
}

/// The position of a key built as `native:case-<index>`.
fn keys_index(key: &ResultKey) -> usize {
    key.check
        .as_str()
        .strip_prefix("native:case-")
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn a_lookup_reply_missing_keys_is_an_error() {
    let hub = FakeHttpHub::start(|_, _, _| (200, r#"{"results": []}"#.to_owned()));
    let key = ResultKey {
        check: "native:case-0".parse().unwrap(),
        hash: InputHash::new("a".repeat(64)).unwrap(),
        platform: None,
    };
    assert!(hub.client().lookup(&[key]).is_err());
}
