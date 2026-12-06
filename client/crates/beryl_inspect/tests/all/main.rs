//! The integration tests of `beryl_inspect`, as one binary: each file under `tests/` used
//! to be a binary of its own, and every one of them linked the crate and its dependencies again
//! after each edit.
//! `recorded_allocation.rs` stays a binary of its own, because it installs a counting global
//! allocator, and a binary has only one.

#[path = "../../../../test_data.rs"]
mod test_data;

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
mod viewer_zoom;

mod report_fixture;
mod stories;

mod effect_escape;
