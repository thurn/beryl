//! A check that fails in a family that ends early is recorded on the verb's activity while the
//! other families still run, so its client can print it before the reply.

use std::sync::mpsc::channel;
use std::time::Duration;

use super::*;
use crate::steps::{Kind, Work};

fn family(name: &str) -> String {
    format!(
        "[family.{name}]\nkind = \"regression\"\nadapter = \"jsonl\"\nplatforms = \"any\"\n\
         always = true\nneeds = []\nlist = \"lister\"\nrun = \"runner {{checks}}\"\n\
         inputs = [\"src\"]\n"
    )
}

#[test]
fn a_confirmed_failure_shows_on_the_activity_while_another_family_runs() {
    let manifest = [family("alpha"), family("beta")].concat();
    let world = world(&manifest, &["src/a.py"], FakeHistory::default());
    *world.launcher.listing.lock().unwrap() =
        "{\"check\": \"alpha:a\"}\n{\"check\": \"beta:b\"}\n".to_owned();
    world
        .launcher
        .script("alpha:a", &[Some("fail"), Some("fail")]);
    let gate = Arc::new(Gate::default());
    *world.launcher.held.lock().unwrap() = Some(("beta:b".to_owned(), gate.clone()));

    let activity = crate::steps::global().begin(Kind::Verb("check".to_owned()), Work::default());
    let heard = activity.subscribe();
    let (done, finished) = channel();
    let runner = {
        let activity = activity.clone();
        let checks = world.checks.clone();
        let ctx = world.ctx.clone();
        std::thread::spawn(move || {
            let _entered = activity.enter();
            let options = RunOptions {
                verb: "check".to_owned(),
                ..options(false)
            };
            let gated = checks.gate(&ctx, &TreeId::new("tree-01").unwrap(), &options);
            let _ = done.send(gated);
        })
    };

    // The timeout only stops a hang: the line comes as soon as alpha's rerun fails.
    loop {
        let line = heard
            .recv_timeout(Duration::from_secs(120))
            .expect("the failure was never reported");
        if line == "failed alpha:a" {
            break;
        }
    }
    assert_eq!(activity.view().failed, ["alpha:a"]);
    assert!(
        finished.try_recv().is_err(),
        "the gate ended before beta ran"
    );

    gate.open();
    let gated = finished.recv().unwrap();
    runner.join().unwrap();
    assert_eq!(outcome(&gated.run, "alpha:a"), Outcome::Fail);
    assert_eq!(outcome(&gated.run, "beta:b"), Outcome::Pass);
    assert_eq!(activity.view().failed, ["alpha:a"]);
}
