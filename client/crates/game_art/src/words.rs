//! The formatter that turns the messages a view carries into the text the player reads.
//!
//! The engine's formatter (`beryl_words`, Fluent and ICU4X) cannot be linked into the client yet:
//! it needs ICU4X 2.4, and the client's text layout (`parley` 0.13) holds ICU4X at 2.3. Until
//! the client moves to `parley` 0.14, this stand-in has the same calls and words a literal as
//! its text, which is every message a view carries today. A message with an id prints as its
//! id and arguments, as `prompt-discard-cards(count=2)`, so a message moved before the switch
//! shows that it is not worded rather than showing nothing.

use beryl_messages::{Arg, ArgName, Msg};
use beryl_protocol::prompt::MsgText;

/// The words of one locale. The client holds one and passes it to whatever formats a message.
#[derive(Clone, Debug, Default)]
pub struct Words;

impl Words {
    /// English.
    #[must_use]
    pub fn english() -> Self {
        Words
    }

    /// The text of `message`.
    #[must_use]
    pub fn format(&self, message: &Msg) -> String {
        self.format_with(message, &[])
    }

    /// The text of `message` with `extra` arguments added, such as the number of choices
    /// picked that the client adds to a prompt's button.
    #[must_use]
    pub fn format_with(&self, message: &Msg, extra: &[(ArgName, Arg)]) -> String {
        match message {
            Msg::Literal(text) => text.clone(),
            Msg::Id(id, args) => {
                let mut args = args.clone();
                args.extend_from_slice(extra);
                MsgText(&Msg::Id(*id, args)).to_string()
            }
        }
    }
}
