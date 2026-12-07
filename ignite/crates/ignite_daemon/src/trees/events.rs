//! Records build-directory changes in the daemon outbox before the next build can start.

use std::sync::Arc;

use ignite_core::ids::{Commit, MachineId, TreeId};
use ignite_core::protocol::Class;
use ignite_core::protocol::hub::Record;
use ignite_core::traits::Hub;

use super::{Locked, Trees};

pub(super) struct Source {
    machine: MachineId,
    ignite: String,
    cloud: Option<Arc<dyn Hub>>,
}

impl Trees {
    pub(crate) fn with_tree_records(
        mut self,
        machine: MachineId,
        ignite: String,
        cloud: Option<Arc<dyn Hub>>,
    ) -> Self {
        std::sync::Arc::get_mut(&mut self.inner)
            .expect("tree records configured before sharing the trees")
            .events = Some(Source {
            machine,
            ignite,
            cloud,
        });
        self
    }

    pub(super) fn record_tree_event(
        &self,
        locked: &Locked,
        tree: &TreeId,
        verb: &str,
        family: Option<String>,
        bytes_freed: Option<u64>,
        commit: Option<&Commit>,
    ) {
        let Some(source) = &self.inner.events else {
            return;
        };
        let at = self.inner.clock.now();
        let record = Record {
            machine: source.machine.clone(),
            ticket: None,
            session: None,
            tree: Some(tree.clone()),
            verb: verb.to_owned(),
            class: Class::Idle,
            family,
            queued_s: 0.0,
            wall_s: 0.0,
            cpu_s: 0.0,
            instructions: None,
            peak_mb: 0,
            outcome: None,
            commit: commit.cloned(),
            ignite: source.ignite.clone(),
            at,
            bytes_freed,
            disk: None,
            compile_units: Vec::new(),
        };
        // Cloud commands have no daemon outbox loop and only one tree.
        if source
            .cloud
            .as_ref()
            .is_some_and(|hub| hub.records(std::slice::from_ref(&record)).is_ok())
        {
            return;
        }
        if let Err(error) = crate::outbox::push_record(&locked.db, &record, at) {
            eprintln!("ignite: could not queue {verb} record for {tree}: {error}");
        }
    }

    pub(super) fn record_seed(&self, tree: &TreeId, kind: &str, commit: &Commit) {
        self.record_tree_event(
            &self.lock(),
            tree,
            "seed",
            Some(kind.to_owned()),
            None,
            Some(commit),
        );
    }
}
