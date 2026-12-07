//! Unit tests for `app_client` internals, run from `app_client_tests` so `app_client` does not
//! compile a second `lib` test harness at `opt-level = 2`.

#[test]
fn an_earlier_frame_keeps_the_later_requests_pending() {
    app_client::internal_tests::feature_tests::an_earlier_frame_keeps_the_later_requests_pending();
}

#[test]
fn every_prompt_shape_has_a_unique_registry_entry() {
    app_client::internal_tests::feature_tests::every_prompt_shape_has_a_unique_registry_entry();
}

#[test]
fn only_visibility_samples_on_the_clock_and_in_a_step_discount_audit_frames() {
    app_client::internal_tests::check_tests::only_visibility_samples_on_the_clock_and_in_a_step_discount_audit_frames();
}
