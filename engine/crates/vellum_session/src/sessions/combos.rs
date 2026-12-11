//! The combo shortcuts the sessions' games may offer ([`Sessions::with_combos`]), and the
//! command that starts one ([`Sessions::combo`]).

use serde_json::json;
use vellum_card::ComboDef;

use super::Sessions;
use crate::SessionError;
use crate::protocol::DecisionId;

impl Sessions {
    /// Lets games started or resumed from now on offer the combo shortcuts of `combos`
    /// (`vellum_cards::COMBOS`). Each game keeps only those whose every piece card is in some
    /// decklist of the game. Sessions without it offer none.
    #[must_use]
    pub fn with_combos(mut self, combos: &'static [&'static ComboDef]) -> Self {
        self.combos = combos;
        self
    }

    /// Starts the combo shortcut `offer` of the human's open decision `decision`
    /// ([`crate::protocol::ComboOffer::offer`]), for `count` iterations if the offer lets the
    /// human choose how many.
    ///
    /// # Errors
    ///
    /// [`SessionError::NoCombo`] when the open decision offers no such combo, which for now is
    /// always: no decision offers one yet.
    pub fn combo(&self, decision: DecisionId, offer: u16, count: u32) -> Result<(), SessionError> {
        let data = json!({ "decision": decision.seq, "offer": offer, "count": count });
        self.with("combo", data, decision.session, |game| {
            game.combo(decision, offer, count)
        })
    }
}
