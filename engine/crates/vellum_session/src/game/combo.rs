//! Combo shortcuts: loops of the human's cards that the session repeats for them, each a
//! `vellum_card::ComboDef` from `vellum_cards::COMBOS`, which the app passes to
//! [`crate::Sessions::with_combos`].

use vellum_card::ComboDef;

use super::Game;

impl Game {
    /// Keeps of `combos` those whose every piece card is in some seat's decklist or sideboard,
    /// as the game starts. Pieces are named cards, so no other game can ever offer one, and a
    /// game that keeps none checks nothing for combos.
    pub(crate) fn keep_combos(&mut self, combos: &'static [&'static ComboDef]) {
        let replay = &self.replay;
        let in_some_list = |card: &str| {
            (replay.decks.iter().chain(&replay.sideboards))
                .flatten()
                .any(|(_, name)| name == card)
        };
        self.combos = (combos.iter().copied())
            .filter(|combo| combo.pieces.iter().all(|&(card, _)| in_some_list(card)))
            .collect();
    }

    /// The combo shortcuts this game may offer ([`Game::keep_combos`]).
    pub(crate) fn combos(&self) -> &[&'static ComboDef] {
        &self.combos
    }
}
