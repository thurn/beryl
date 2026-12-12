//! Every integration test of the session in one test binary. Each file under `tests/` is a
//! module here rather than a binary of its own: each binary links the whole engine and every
//! card (about 55 MB), so 39 of them made each rules change relink 39 binaries, and on macOS
//! each newly linked binary waits for the system's malware scan on its first launch.

mod common;

/// The folder of the frozen saves, opened through the helper so that the saves are inputs of
/// the tests that replay them.
pub(crate) fn saves_dir() -> std::path::PathBuf {
    let relative = "engine/crates/vellum_session/tests/saves";
    vellum_test_files::read_dir(relative).expect("the saves folder");
    vellum_test_files::root()
        .expect("a checkout")
        .join(relative)
}
#[path = "common/play.rs"]
mod play;

mod ability_choices;
mod ability_events;
mod answers;
mod asks;
mod auto_settings;
mod cancel;
mod candidates;
mod card_records;
mod card_shapes;
mod casting_and_combat;
mod chance;
mod checkpoints;
mod chosen_values;
mod class_levels;
mod clicks;
mod closing;
mod combos;
mod commander_start;
mod controlled;
mod copy_saves;
mod corpus;
mod cost_replay;
mod counters;
mod decider_saves;
mod declarations;
mod delegate;
mod divisions;
mod effort_replay;
mod extra_turn_button;
mod face_down;
mod fair;
mod fair_mulligans;
mod free_casts;
mod full_control;
mod fuzz;
mod game_over;
mod game_structure;
mod games_ledger;
mod graveyard_tabs;
mod hidden_picks;
mod large_protocol;
mod mana_prompts;
mod modes;
mod multiplayer;
mod object_states;
mod opening_hand;
mod own_turn;
mod paid_costs;
mod payments;
mod phyrexian_cost;
mod picks;
mod pointless_targets;
mod preview;
mod printings;
mod private_looks;
mod promotion;
mod prompt;
mod protocol_facts;
mod refused;
mod replacement_saves;
mod resume_folder;
mod revealed_hands;
mod saves;
mod script;
mod script_build;
mod script_manual;
mod spree_and_special_actions;
mod table_saves;
mod write_failures;

mod script_order;
mod script_piles;
mod script_spans;
mod script_timing;
mod seen_cards;
mod sessions;
mod shared_deck;
mod smart_stops;
mod split_second;
mod splits;
mod stalls;
mod start_decks;
mod stop_places;
mod stopped_games;
mod streaming;
mod subgame;
mod table_actions;
mod undo;
mod zone_picks;

/// A file under `tests/` that this file does not declare would never be compiled or run, since
/// the crate turns off cargo's automatic test targets (`autotests = false`).
#[test]
fn every_test_file_is_a_module_here() {
    let declared = include_str!("main.rs");
    let mut missing = Vec::new();
    for entry in vellum_test_files::read_dir("engine/crates/vellum_session/tests")
        .expect("the tests directory")
    {
        let path = entry.expect("a directory entry").path();
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let is_test_file = path.extension().is_some_and(|e| e == "rs") && stem != "main";
        if is_test_file && !declared.contains(&format!("\nmod {stem};")) {
            missing.push(stem.to_owned());
        }
    }
    assert!(
        missing.is_empty(),
        "add `mod <name>;` to tests/main.rs for {missing:?}"
    );
}
