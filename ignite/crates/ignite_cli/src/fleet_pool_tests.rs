//! Tests of `ignite fleet pool --source`.

use ignite_core::fleet::FleetSettings;
use ignite_core::protocol::client::Exit;
use ignite_core::shares::Source;
use ignite_core::time::Timestamp;

use super::*;

fn operator() -> Editor {
    Editor {
        now: Timestamp::EPOCH,
        session: false,
    }
}

#[test]
fn pool_source_sets_one_allocation_and_default_removes_it() {
    let add = FleetCommand::Pool {
        general: None,
        source: vec!["bug_reports=1000".to_owned()],
    };
    let saved = edit(&add, FleetSettings::default(), operator(), |update| {
        Ok(update.settings.clone())
    })
    .unwrap();
    let allocations = serde_json::from_value::<FleetSettings>(saved.json.unwrap())
        .unwrap()
        .allocations
        .unwrap();
    assert_eq!(allocations.general, None);
    assert_eq!(allocations.sources.len(), 1);
    assert_eq!(allocations.sources[&Source::BugReports], 1000);

    let before = FleetSettings {
        allocations: Some(allocations),
        ..FleetSettings::default()
    };
    let clear = FleetCommand::Pool {
        general: None,
        source: vec!["bug_reports=default".to_owned()],
    };
    let mut written = None;
    edit(&clear, before, operator(), |update| {
        written = Some(update.settings.clone());
        Ok(update.settings.clone())
    })
    .unwrap();
    assert!(written.unwrap().allocations.unwrap().sources.is_empty());
}

#[test]
fn pool_source_refuses_unknown_keys_and_weights_over_the_limit() {
    let error = parse_source("nope=1").unwrap_err();
    assert!(error.contains("bug_reports"), "{error}");
    assert!(parse_source("flaky").is_err());
    assert!(parse_source("flaky=-1").is_err());
    let command = FleetCommand::Pool {
        general: None,
        source: vec!["flaky=100001".to_owned()],
    };
    let result = edit(&command, FleetSettings::default(), operator(), |_| {
        panic!("an out-of-range weight must not be sent")
    });
    assert_eq!(result.unwrap_err().exit, Exit::Usage);
}

#[test]
fn pool_line_lists_every_source() {
    let text = pool_line(&FleetSettings::default());
    for source in Source::ALL {
        assert!(text.contains(source.key()), "{text}");
    }
    assert!(text.contains("default"));
}
