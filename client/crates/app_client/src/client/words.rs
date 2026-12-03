//! The client's one formatter, which turns the messages in the session's views into the text
//! the player reads. The client passes it, in `HudIn` and the features' inputs, to whatever
//! draws a message.

use beryl_messages::Msg;
use game_table::words::Words;

use super::Client;

impl Client {
    /// The formatter the client draws the views' messages with: English, the only language the
    /// client offers.
    #[must_use]
    pub fn words(&self) -> &Words {
        &self.words
    }

    /// The text of each of `messages`, in order.
    pub(super) fn format_all(&self, messages: &[Msg]) -> Vec<String> {
        messages
            .iter()
            .map(|message| self.words.format(message))
            .collect()
    }
}
