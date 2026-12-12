//! A revealed top card put into its player's hand, and the life its mana value costs: "Reveal
//! the top card of your library and put it into your hand. You lose life equal to its mana
//! value", as Ad Nauseam says, and the choice of who loses it, as Caustic Bronco says.

use super::Ctx;
use crate::effect::{Amount, Effect, Objects, Players};

impl Ctx {
    /// The clauses of a sequence that begins by revealing the top card of your library and
    /// putting it into your hand, or `None` for any other sequence.
    pub(super) fn revealed_to_hand(&mut self, effects: &[Effect]) -> Option<Vec<String>> {
        let [
            Effect::Reveal(Objects::LibraryTop {
                players: Players::You,
                count: 1,
            }),
            Effect::ReturnToHand(Objects::Those),
            rest @ ..,
        ] = effects
        else {
            return None;
        };
        // Oracle names the card once as "it" and once as "that card": Caustic Bronco puts "it"
        // into the hand and reads "that card's mana value"; Ad Nauseam puts "that card" there
        // and reads "its mana value".
        let reveal = |card: &str| {
            format!("reveal the top card of your library and put {card} into your hand")
        };
        let mut clauses = Vec::new();
        match rest {
            // "You lose life equal to that card's mana value if this creature isn't saddled.
            // Otherwise, each opponent loses that much life."
            [
                Effect::If {
                    condition,
                    then:
                        Effect::LoseLife {
                            player: first,
                            amount: amount @ Amount::ManaValue(Objects::Those),
                        },
                    otherwise:
                        Some(Effect::LoseLife {
                            player: second,
                            amount: other,
                        }),
                },
            ] if amount == other => {
                let condition = self.condition(*condition);
                clauses.push(reveal("it"));
                let who = self.player(*first);
                let verb = if *first == Players::You {
                    "lose"
                } else {
                    "loses"
                };
                clauses.push(format!(
                    "{who} {verb} life equal to that card's mana value if {condition}"
                ));
                let otherwise =
                    self.clause(*second, ("lose", "loses"), |_| "that much life".to_owned());
                clauses.push(format!("otherwise, {otherwise}"));
            }
            rest => {
                clauses.push(reveal("that card"));
                clauses.extend(self.sequence(rest));
            }
        }
        Some(clauses)
    }
}
