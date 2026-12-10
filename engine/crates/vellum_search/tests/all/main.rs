//! The agents' tests, in one binary: they play real cards through the crate's public API.
//! Only `allocations` has a binary of its own, because it installs a global allocator.

mod common;

mod agents;
mod bounce;
mod calibrate;
mod card_names;
mod card_shapes;
mod casting_and_combat;
mod crowded;
mod deadguy_ale;
mod decking;
mod dimir_hogaak;
mod doomsday;
mod eldrazi_aggro;
mod entry_choices;
mod estimate;
mod expert;
mod families;
mod forgetful_fish;
mod frozen;
mod game_structure;
mod games;
mod greedy;
mod hold;
mod identical_triggers;
mod jeskai_control;
mod legacy_lands;
mod library_top;
mod long;
mod lucca_pairings;
mod main_two;
mod mcts;
mod miniature;
mod multiplayer;
mod omni_aluren;
mod outgrow;
mod overlay;
mod random_discard;
mod rollout;
mod sacrifice;
mod search_zones;
mod shared;
mod shrink;
mod turn;
mod waste;
