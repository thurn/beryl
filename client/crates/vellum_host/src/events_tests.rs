//! The developer host's key table: the keys it binds beyond letters, digits and the first few
//! editing keys, which `vellum_desktop` forwards as the header's additive `VELLUM_KEY_` codes.

use super::*;

#[test]
fn the_keys_the_installed_host_forwards_are_bound_here() {
    let table = [
        (WinitKey::Home, KeyCode::Home),
        (WinitKey::End, KeyCode::End),
        (WinitKey::PageUp, KeyCode::PageUp),
        (WinitKey::PageDown, KeyCode::PageDown),
        (WinitKey::F1, KeyCode::F1),
        (WinitKey::F2, KeyCode::F2),
        (WinitKey::F3, KeyCode::F3),
        (WinitKey::F4, KeyCode::F4),
        (WinitKey::F5, KeyCode::F5),
        (WinitKey::F6, KeyCode::F6),
        (WinitKey::F7, KeyCode::F7),
        (WinitKey::F8, KeyCode::F8),
        (WinitKey::F9, KeyCode::F9),
        (WinitKey::F10, KeyCode::F10),
        (WinitKey::F12, KeyCode::F12),
        (WinitKey::Minus, KeyCode::Minus),
        (WinitKey::Equal, KeyCode::Equal),
        (WinitKey::Comma, KeyCode::Comma),
        (WinitKey::Period, KeyCode::Period),
        (WinitKey::Slash, KeyCode::Slash),
        (WinitKey::BracketLeft, KeyCode::BracketLeft),
        (WinitKey::BracketRight, KeyCode::BracketRight),
        (WinitKey::Backslash, KeyCode::Backslash),
        (WinitKey::ControlLeft, KeyCode::Control),
        (WinitKey::ControlRight, KeyCode::Control),
    ];
    for (code, expected) in table {
        assert_eq!(key_code(code), Some(expected), "{code:?}");
    }
}

/// F11 toggles fullscreen in the host, so no client key is bound to it.
#[test]
fn f11_is_not_a_client_key() {
    assert_eq!(key_code(WinitKey::F11), None);
}
