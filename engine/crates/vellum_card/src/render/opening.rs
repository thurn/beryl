//! Templates for an action from an opening hand ([`crate::Ability::opening_hand`]): "If this
//! card is in your opening hand, you may begin the game with it on the battlefield" and "You
//! may reveal this card from your opening hand. If you do, ..." (CR 103.6a, CR 103.6b).

use super::Ctx;
use super::abilities::sentences;
use super::words::{counted, uncapitalized};
use crate::ability::OpeningHand;
use crate::effect::{Effect, Objects};

impl Ctx {
    /// The paragraph of an action from an opening hand. Its first instruction says what the
    /// action is: the card put onto the battlefield, or revealed. The instructions after it
    /// happen only when the player takes the action, and say so with "If you do".
    pub(super) fn opening_hand(&mut self, opening: OpeningHand) -> String {
        let (first, rest): (&Effect, &[Effect]) =
            if let Effect::Sequence([first, rest @ ..]) = opening.action {
                (first, rest)
            } else {
                (opening.action, &[])
            };
        let condition = opening.only_if.map(|c| self.condition(*c));
        let action = if let (Effect::Reveal(Objects::This), None) = (first, &condition) {
            "You may reveal this card from your opening hand.".to_owned()
        } else if let Effect::PutOntoBattlefield(onto) = first
            && onto.objects == Objects::This
        {
            let counters = onto.counters.map_or_else(String::new, |(kind, n)| {
                let name = kind.name();
                let what = counted(n, &format!("{name} counter"), &format!("{name} counters"));
                format!(" with {what} on it")
            });
            match condition {
                // "If this card is in your opening hand and you're not the starting player, you
                // may begin the game with this card on the battlefield".
                Some(condition) => format!(
                    "If this card is in your opening hand and {condition}, you may begin the game \
                     with this card on the battlefield{counters}."
                ),
                None => format!(
                    "If this card is in your opening hand, you may begin the game with it on the \
                     battlefield{counters}."
                ),
            }
        } else {
            let clauses = self.effect(opening.action);
            let condition = condition.map_or_else(String::new, |c| format!(" and {c}"));
            return format!(
                "If this card is in your opening hand{condition}, you may {}",
                uncapitalized(&sentences(&clauses))
            );
        };
        if rest.is_empty() {
            return action;
        }
        let rest = match rest {
            [one] => self.effect(one),
            more => self.effect(&Effect::Sequence(more)),
        };
        // Before the first turn, a player's next upkeep or main phase is their first, as
        // Devourer of Destiny's "at the beginning of your first upkeep" says.
        let rest = sentences(&rest)
            .replace("your next precombat main phase", "your first main phase")
            .replace("your next ", "your first ");
        format!("{action} If you do, {}", uncapitalized(&rest))
    }
}
