//! The integration tests of `beryl_inspect`, as one binary: each file under `tests/` used
//! to be a binary of its own, and every one of them linked the crate and its dependencies again
//! after each edit.
//! `recorded_allocation.rs` stays a binary of its own, because it installs a counting global
//! allocator, and a binary has only one.

#[path = "../../../../test_data.rs"]
mod test_data;

/// Path to a `beryl_inspect` binary (`client` or `gate`) built by `[product.client]` in
/// `target/<profile>/`, one directory above this integration test binary in `target/<profile>/deps/`.
pub(crate) fn inspect_bin(name: &str) -> std::path::PathBuf {
    let exe = std::env::current_exe().expect("current test executable path");
    let target_dir = exe
        .parent()
        .and_then(|deps| deps.parent())
        .expect("test binary sits in target/<profile>/deps/");
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    let path = target_dir.join(file);
    assert!(
        path.is_file(),
        "expected `{name}` binary at {} (build `[product.client]` or run `cargo build -p beryl_inspect --bin {name}`)",
        path.display()
    );
    path
}

mod bug_moments;
mod chrome;
mod cli;
mod conventions;
mod differential;
mod enhanced_effects;
mod explain;
mod faults;
mod frame_allocation;
mod furniture;
mod gate;
mod hud;
mod log;
mod manual_table;
mod map;
mod motion_recordings;
mod opening;
mod pack;
mod pointer_held;
mod pointer_twin;
#[path = "profiles/prompt_placement.rs"]
mod prompt_placement;
mod prompts;
mod prompts_declare;
mod prompts_divide;
mod prompts_double_press;
mod prompts_order;
mod prompts_pick;
mod prompts_split;
mod recorded;
mod reduced_motion;
mod relabel;
mod replay;
mod resize_animation;
mod runner;
mod screens;
mod specs;
mod stress;
mod tiers;
mod unit;
mod viewer_zoom;

mod report_fixture;
mod stories;

mod effect_escape;
