//! The formatter that turns the messages a view carries into the text the player reads: the
//! engine's `vellum_words`, so the client and the command-line tools word a message the same way.

use kit_ui::element::Part;
use vellum_messages::{MessageId, Msg};
pub use vellum_words::Words;

/// English, built once: the words a `Show` or a test starts with until the client gives it
/// its own.
#[must_use]
pub fn english() -> Words {
    static ENGLISH: std::sync::LazyLock<Words> = std::sync::LazyLock::new(Words::english);
    ENGLISH.clone()
}

/// What the message `id`, which has no arguments, says.
#[must_use]
pub fn say(words: &Words, id: MessageId) -> String {
    words.format(&Msg::Id(id, Vec::new()))
}

/// The words of one part of a key hint (`kit_ui::element::describe`) on the Mac if `mac`: a
/// modifier key's name, which differs by platform, or a key's name, which is a message for a
/// key that is a word (`Return`) and the binding's own text for a letter, a digit or a symbol.
#[must_use]
pub fn key_part(words: &Words, mac: bool, part: Part<'_>) -> String {
    let mac_flag = i64::from(mac);
    let message = match part {
        Part::Control => Msg::screen_key_control(),
        Part::Option => Msg::screen_key_option(mac_flag),
        Part::Shift => Msg::screen_key_shift(),
        Part::Command => Msg::screen_key_command(mac_flag),
        Part::Key(name) => match name {
            "Space" => Msg::screen_key_space(),
            "Tab" => Msg::screen_key_tab(),
            "Escape" => Msg::screen_key_escape(),
            "Return" => Msg::screen_key_return(),
            "Enter" => Msg::screen_key_enter(),
            "Backspace" => Msg::screen_key_backspace(),
            "Delete" => Msg::screen_key_delete(),
            "ForwardDelete" => Msg::screen_key_forward_delete(),
            "ArrowUp" => Msg::screen_key_arrow_up(),
            "ArrowDown" => Msg::screen_key_arrow_down(),
            "ArrowLeft" => Msg::screen_key_arrow_left(),
            "ArrowRight" => Msg::screen_key_arrow_right(),
            "Home" => Msg::screen_key_home(),
            "End" => Msg::screen_key_end(),
            "PageUp" => Msg::screen_key_page_up(),
            "PageDown" => Msg::screen_key_page_down(),
            other => return other.to_owned(),
        },
    };
    words.format(&message)
}

/// The words that show `binding` beside a command on the Mac if `mac` (`describe`), written
/// with `words`.
#[must_use]
pub fn describe_key(words: &Words, binding: &str, mac: bool) -> String {
    kit_ui::element::describe(binding, mac, &|part| key_part(words, mac, part))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every modifier and named key writes what `describe` wrote before the key names were
    /// messages, on the Mac and elsewhere.
    #[test]
    fn key_hints_read_as_they_did_before_they_were_messages() {
        let words = english();
        let old = [
            ("Cmd+Z", true, "Cmd+Z"),
            ("Cmd+Z", false, "Ctrl+Z"),
            ("Cmd+Shift+Z", true, "Shift+Cmd+Z"),
            ("Ctrl+Option+Shift+Cmd+K", true, "Ctrl+Option+Shift+Cmd+K"),
            ("Ctrl+Option+Shift+Cmd+K", false, "Ctrl+Alt+Shift+K"),
            ("Meta+K", false, "Meta+K"),
            ("Cmd+Return", true, "Cmd+Return"),
            ("Space", true, "Space"),
            ("Escape", false, "Escape"),
            ("Enter", false, "Enter"),
            ("Cmd+Backspace", true, "Cmd+Backspace"),
            ("ForwardDelete", true, "ForwardDelete"),
            ("ArrowLeft", true, "ArrowLeft"),
            ("PageDown", false, "PageDown"),
            ("Home", false, "Home"),
            ("F5", false, "F5"),
            ("Cmd++", true, "Cmd++"),
            ("Hyper+K", true, ""),
        ];
        for (binding, mac, written) in old {
            assert_eq!(describe_key(&words, binding, mac), written, "{binding}");
        }
    }
}
