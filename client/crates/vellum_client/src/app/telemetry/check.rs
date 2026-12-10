//! The crash check (`just crash-check`): proves that a crash from a release build reaches Sentry.
//!
//! `VELLUM_CRASH_CHECK` is read only when it is set. A windowless run with it set keeps its
//! telemetry on, which a windowless run does not otherwise have. When its value is a run id, the
//! run also panics on purpose once telemetry has started, and the event carries the tag
//! `vellum.check=<run id>`. When its value is empty, the run only starts telemetry, so that its
//! uploader sends the event the earlier run left in the spool.

/// The name of the environment variable.
const VARIABLE: &str = "VELLUM_CRASH_CHECK";

/// The longest run id the check accepts.
const LONGEST_ID: usize = 64;

/// The variable's value: a run id, or the empty text, or `None` when it is not set.
pub(super) fn requested() -> Option<String> {
    std::env::var(VARIABLE).ok()
}

/// Panics with the tag for `run` when it is a run id, and does nothing for an empty value or
/// `None`. A value that is not a short word of letters, digits and dashes is refused, so that the
/// tag and the panic message hold nothing but an id.
pub(super) fn panic_if_asked(run: Option<&str>) {
    let Some(run) = run.filter(|run| !run.is_empty()) else {
        return;
    };
    if run.len() > LONGEST_ID || !run.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        eprintln!("vellum: {VARIABLE} is not a run id of letters, digits and dashes, so no crash");
        return;
    }
    vellum_telemetry::crash::panic_for_check(run)
}

/// Runs `--crash-test`: starts telemetry as a desktop run does, which starts the monitor of
/// native crashes, then faults as `fault` says, so a test sees a minidump reach the spool.
#[cfg(feature = "tools")]
pub fn crash_test(
    options: &crate::options::Options,
    fault: crate::crash_test::Fault,
) -> std::process::ExitCode {
    let (settings, _, _) = super::super::saved::player_settings(options);
    let hooks = super::Hooks::for_run(options, settings.as_ref());
    if hooks.native.is_none() {
        eprintln!("vellum: --crash-test: the monitor of native crashes did not start");
        return std::process::ExitCode::from(1);
    }
    crate::crash_test::fault(fault)
}
