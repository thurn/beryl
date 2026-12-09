//! One template per [`KeywordEffect`]: the keyword action's words, with Oracle's reminder
//! text where cards print it.

use super::Ctx;
use crate::effect::{Amount, KeywordEffect, Players};

impl Ctx {
    /// The clauses a keyword-defined instruction says.
    pub(super) fn keyword_effect(&mut self, effect: &KeywordEffect) -> Vec<String> {
        match *effect {
            KeywordEffect::Bolster { player, count } => vec![self.bolster(player, count)],
            KeywordEffect::ExileFaceDown(objects) => {
                vec![self.acts(("exile", "exiles"), objects, " face down")]
            }
            KeywordEffect::ExiledIfItLeaves(objects) => {
                let them = self.objects(objects);
                vec![format!(
                    "if {them} would leave the battlefield, exile it instead of putting it \
                     anywhere else"
                )]
            }
        }
    }

    /// "Bolster 2. (Choose a creature with the least toughness among creatures you control and
    /// put two +1/+1 counters on it.)": the count as a numeral, and in the reminder spelled out.
    fn bolster(&mut self, player: Players, count: Amount) -> String {
        let clause = self.clause(player, ("bolster", "bolsters"), |c| c.amount(count));
        let counters = match (player, count) {
            (Players::You, Amount::Fixed(1)) => "a +1/+1 counter".to_owned(),
            (Players::You, Amount::Fixed(n)) => {
                format!("{} +1/+1 counters", super::words::number(n))
            }
            _ => return clause,
        };
        format!(
            "{clause}. (Choose a creature with the least toughness among creatures you control \
             and put {counters} on it.)"
        )
    }
}
