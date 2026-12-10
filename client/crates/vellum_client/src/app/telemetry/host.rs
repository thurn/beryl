//! The desktop host that loaded this library, which every telemetry event and crash report
//! names beside the library's own commit, so that a fault in one host build can be told apart.

use std::sync::{Mutex, PoisonError};

use vellum_telemetry::facts::Facts;

/// The host as `vellum_client_new` read it from `VellumConfig`: its interface version
/// (`major << 16 | minor`, 0 from a host of minor 5 or lower or from no host) and its commit.
static HOST: Mutex<(u32, Option<String>)> = Mutex::new((0, None));

/// Records the host that started the client.
pub(crate) fn set_host(interface: u32, commit: Option<String>) {
    *HOST.lock().unwrap_or_else(PoisonError::into_inner) = (interface, commit);
}

/// Sets the library's commit and update channel in `facts`, and the host [`set_host`] recorded.
pub(super) fn set_build(facts: &mut Facts, commit: &str, channel: &str) {
    let (interface, host_commit) = HOST.lock().unwrap_or_else(PoisonError::into_inner).clone();
    facts.set_build(commit, channel);
    facts.set_host(interface, host_commit.as_deref());
}
