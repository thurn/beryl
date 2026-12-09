//! Every key code in the header names the client key at its index in `KEY_CODES`, and F11, which
//! a host keeps for fullscreen, has no code.

use kit_ui::input::KeyCode;
use vellum_client::ffi::KEY_CODES;

const HEADER: &str = include_str!("../../include/vellum_client.h");

#[test]
fn header_key_codes_name_the_keys_at_their_indexes() {
    let mut seen = 0;
    for line in HEADER.lines() {
        let Some(rest) = line.trim().strip_prefix("VELLUM_KEY_") else {
            continue;
        };
        let Some((name, value)) = rest.split_once(" = ") else {
            continue;
        };
        // The phases share the prefix and are their own enum.
        if matches!(name, "DOWN" | "REPEAT" | "UP") {
            continue;
        }
        let index: usize = value.trim_end_matches(',').parse().expect("a number");
        let key = format!("{:?}", KEY_CODES[index]).to_uppercase();
        assert_eq!(key, name.replace('_', ""), "code {index}");
        seen += 1;
    }
    assert_eq!(seen, KEY_CODES.len(), "every code is in the header");
    assert!(!KEY_CODES.contains(&KeyCode::F11));
}
