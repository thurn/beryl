//! The formatter the show writes the table's own labels with.

use game_table::table::pile_names;
use game_table::words::Words;

use super::Show;

impl Show {
    /// The words the show writes the table's own labels with (`set_words`).
    #[must_use]
    pub fn words(&self) -> &Words {
        &self.words
    }

    /// Writes the table's own labels with `words` from now on: the names of the piles and the
    /// tags a permanent shows. Views already shaped keep the words they were shaped with.
    pub fn set_words(&mut self, words: &Words) {
        self.pile_names = pile_names(words);
        self.words = words.clone();
    }
}
