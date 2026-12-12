//! The integration tests of `app_client`, as one binary: each file under `tests/` used
//! to be a binary of its own, and every one of them linked the crate and its dependencies again
//! after each edit.
//! `frame_allocation.rs` and `play_allocation.rs` stay binaries of their own,
//! because each installs a counting global allocator, and a binary has only one. The tests'
//! shared table and scripts, `common`, sit beside them.

#[path = "../../../../test_data.rs"]
mod test_data;

fn reference() -> &'static game_table::table::Layout {
    use game_table::{profiles::Profile, table::Layout};
    use std::sync::OnceLock;

    static REFERENCE: OnceLock<Layout> = OnceLock::new();
    REFERENCE.get_or_init(|| {
        let data = test_data::data();
        Profile::for_window(&data.profiles, data.profiles.fallback().usual_window())
            .reference_layout()
            .unwrap()
    })
}

mod ability_printings;
mod about;
mod amethyst;
mod analytics;
mod avatar_glow;
mod background_mute;
mod bug_report;
mod catalog_scroll;
mod checks;
mod collapsed_row;
#[path = "../common/mod.rs"]
mod common;
mod compile_in_parts;
mod contract;
mod creature_row;
mod drawn;
mod driver;
mod elements;
mod faces;
mod failure_notice;
mod fan_scroll;
mod flat_layer;
mod flat_text;
mod focus_look;
mod focus_state;
mod focus_targets;
mod full_control_hold;
mod game_compact;
mod game_log;
mod game_over;
mod gesture;
mod hand_cost;
mod handoff;
mod hud;
mod idle;
mod input_tab;
mod inspect;
mod lobby;
mod locale;
mod manual;
mod manual_assists;
mod manual_auto_tap;
mod manual_controls;
mod manual_drop;
mod manual_nav;
mod manual_start;
mod manual_viewer;
mod nav_edges;
mod nav_gestures;
mod nav_input;
mod nav_routing;
mod notices;
mod object_states;
mod opening_hand;
mod orb;
mod order_touch;
mod own;
mod phase_drawer;
mod pickup;
mod piles;
mod pointer;
mod pointer_source;
mod primary_key;
mod prompt_browser;
mod prompt_heading;
mod prompts;
mod reduce_motion;
mod release_held;
mod reorder;
mod report_captures;
mod revealed;
mod screens;
mod screens_compact;
mod scroll;
mod scroll_compact;
mod scroll_focus;
mod seen_cards;
mod settings_menu;
mod settings_sheet;
mod shadows;
mod shortcuts;
mod stack_aura;
mod start_effort;
mod table;
mod testing_screen;
mod text_field;
mod tools;
mod touch;
mod tray_slider;
mod unit;
mod venture_choosers;
mod verbs_count;
mod verbs_fly;
mod verbs_fly_compact;
mod widgets;
mod window_requests;

const REGULAR: kit_base::data::profiles::SizeClass = kit_base::data::profiles::SizeClass::Regular;
const COMPACT: kit_base::data::profiles::SizeClass = kit_base::data::profiles::SizeClass::Compact;
