//! One template per [`KeywordEffect`]: the keyword action's words, with Oracle's reminder
//! text where cards print it.

use super::Ctx;
use crate::effect::{Amount, KeywordEffect, Objects, Players};

impl Ctx {
    /// The clauses a keyword-defined instruction says.
    pub(super) fn keyword_effect(&mut self, effect: &KeywordEffect) -> Vec<String> {
        match *effect {
            KeywordEffect::Bolster { player, count } => vec![self.bolster(player, count)],
            KeywordEffect::ExileFaceDown(objects) => {
                vec![self.acts(("exile", "exiles"), objects, " face down")]
            }
            KeywordEffect::Fabricate { count, .. } => {
                vec![super::abilities::fabricate_choice(count)]
            }
            KeywordEffect::Exploit => vec!["you may sacrifice a creature".to_owned()],
            KeywordEffect::ExiledIfItLeaves(objects) => {
                let them = self.objects(objects);
                vec![format!(
                    "if {them} would leave the battlefield, exile it instead of putting it \
                     anywhere else"
                )]
            }
            KeywordEffect::Connive { objects, count } => vec![self.connive(objects, count)],
            KeywordEffect::Learn(player) => vec![self.learn(player)],
            KeywordEffect::Clash { opponent } => vec![self.clash(opponent)],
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

    /// "This creature connives. (Draw a card, then discard a card. If you discarded a nonland
    /// card, put a +1/+1 counter on this creature.)", "target attacking creature connives X":
    /// the count is said only when it is not one.
    fn connive(&mut self, objects: Objects, count: Amount) -> String {
        let verb = if self.is_plural(objects) {
            "connive"
        } else {
            "connives"
        };
        let who = self.objects(objects);
        let clause = if matches!(count, Amount::Fixed(1)) {
            format!("{who} {verb}")
        } else {
            format!("{who} {verb} {}", self.amount(count))
        };
        let reminder = match (objects, count) {
            (Objects::This, Amount::Fixed(1)) => {
                "Draw a card, then discard a card. If you discarded a nonland card, put a \
                 +1/+1 counter on this creature."
                    .to_owned()
            }
            (_, Amount::Fixed(n)) if n > 1 => {
                let n = super::words::number(n);
                let it = if objects == Objects::This {
                    "this creature"
                } else {
                    "that creature"
                };
                format!(
                    "Draw {n} cards, then discard {n} cards. Put a +1/+1 counter on {it} for \
                     each nonland card discarded this way."
                )
            }
            (_, Amount::X) => "Draw X cards, then discard X cards. Put a +1/+1 counter on \
                               that creature for each nonland card discarded this way."
                .to_owned(),
            _ => return clause,
        };
        format!("{clause}. ({reminder})")
    }

    /// "Learn. (You may reveal a Lesson card you own from outside the game and put it into
    /// your hand, or discard a card to draw a card.)", Sparring Regimen's printed reminder.
    fn learn(&mut self, player: Players) -> String {
        let clause = self.clause(player, ("learn", "learns"), |_| String::new());
        if player != Players::You {
            return clause;
        }
        format!(
            "{clause}. (You may reveal a Lesson card you own from outside the game and put it \
             into your hand, or discard a card to draw a card.)"
        )
    }

    /// "Clash with an opponent": an opponent, of whom the clasher chooses one. The reminder
    /// text, "(Each clashing player reveals the top card of their library, then puts that card
    /// on their choice of the top or bottom. A player wins if their card had a greater mana
    /// value.)", ends the whole ability on the cards that print it, so the clause has none.
    fn clash(&mut self, opponent: Players) -> String {
        let who = if matches!(opponent, Players::EachOpponent) {
            "an opponent".to_owned()
        } else {
            self.player(opponent)
        };
        self.clause(Players::You, ("clash", "clashes"), |_| {
            format!("with {who}")
        })
    }
}
