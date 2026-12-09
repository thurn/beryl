//! The client's one formatter, which turns the messages in the session's views into the text
//! the player reads. The client passes it, in `HudIn` and the features' inputs, to whatever
//! draws a message.

use game_table::words::Words;
use vellum_messages::Msg;

use super::Client;

impl Client {
    /// The formatter the client draws the views' messages with.
    #[must_use]
    pub fn words(&self) -> &Words {
        &self.words
    }

    /// Replaces the client's formatter so subsequent frames draw messages in its locale.
    pub fn set_words(&mut self, words: Words) {
        self.show.set_words(&words);
        self.words = words;
    }

    /// The text of each of `messages`, in order.
    pub(super) fn format_all(&self, messages: &[Msg]) -> Vec<String> {
        messages
            .iter()
            .map(|message| self.words.format(message))
            .collect()
    }
}
