//! A revealed top card put into its player's hand, and a choice of who loses life equal to its
//! mana value, as Caustic Bronco says. A sequence with no such choice is `revealed_then`'s.

use super::Ctx;
use crate::effect::{Amount, Effect, Objects, Players};

impl Ctx {
    /// The clauses of a sequence that reveals the top card of your library, puts it into your
    /// hand, and then has one player or another lose life equal to its mana value, or `None` for
    /// any other sequence.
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
                clauses.push(
                    "reveal the top card of your library and put it into your hand".to_owned(),
                );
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
            _ => return None,
        }
        Some(clauses)
    }
}
