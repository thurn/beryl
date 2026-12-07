//! Unit tests for `beryl_inspect` internals, run from `beryl_inspect_tests` so `beryl_inspect`
//! does not compile a second `lib` test harness at `opt-level = 2`.

#[test]
fn the_same_tree_is_at_no_distance() {
    beryl_inspect::internal_tests::moment_tests::the_same_tree_is_at_no_distance();
}

#[test]
fn a_moved_card_is_as_far_as_it_moved_and_a_lost_one_counts_whole() {
    beryl_inspect::internal_tests::moment_tests::a_moved_card_is_as_far_as_it_moved_and_a_lost_one_counts_whole();
}

#[test]
fn two_runs_never_share_a_file() {
    beryl_inspect::internal_tests::timeline_tests::two_runs_never_share_a_file();
}

#[test]
fn bare_prefix_matches_card_directory_without_sibling_prefix_collision() {
    beryl_inspect::internal_tests::corpus_tests::bare_prefix_matches_card_directory_without_sibling_prefix_collision();
}

#[test]
fn scoped_merge_replaces_only_requested_prefixes() {
    beryl_inspect::internal_tests::corpus_tests::scoped_merge_replaces_only_requested_prefixes();
}

#[test]
fn a_manifest_names_its_library_path_dependencies_but_not_its_dev_dependencies() {
    beryl_inspect::internal_tests::sources_tests::a_manifest_names_its_library_path_dependencies_but_not_its_dev_dependencies();
}

#[test]
fn the_grant_comes_from_ignites_file_first() {
    beryl_inspect::internal_tests::runner_tests::the_grant_comes_from_ignites_file_first();
}

#[test]
fn a_growing_grant_starts_more_threads_while_jobs_remain() {
    beryl_inspect::internal_tests::runner_tests::a_growing_grant_starts_more_threads_while_jobs_remain();
}

#[test]
fn no_test_starts_after_the_stop() {
    beryl_inspect::internal_tests::runner_tests::no_test_starts_after_the_stop();
}

#[test]
fn parsed_cache_evicts_least_recently_used_entry() {
    beryl_inspect::internal_tests::recordings_tests::parsed_cache_evicts_least_recently_used_entry(
    );
}
