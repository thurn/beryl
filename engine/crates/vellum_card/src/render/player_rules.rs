//! The templates of a rule change to players themselves ([`PlayerRules`]): "your life total
//! can't change", "players can't gain life", "you have hexproof".

use super::Ctx;
use crate::continuous::{Duration, Governed, PlayerRules};
use crate::effect::{Effect, Players};

impl Ctx {
    /// A change to players themselves: "your life total can't change and you gain protection
    /// from everything" ([CR 119.8], [CR 702.16j]).
    ///
    /// [CR 119.8]: https://yawgatog.com/resources/magic-rules/#R1198
    /// [CR 702.16j]: https://yawgatog.com/resources/magic-rules/#R70216j
    pub(super) fn player_rules(
        &mut self,
        players: Players,
        changes: PlayerRules,
        grant: bool,
    ) -> String {
        let mut clauses = Vec::new();
        if changes.contains(PlayerRules::LIFE_CANT_CHANGE) {
            let whose = self.possessive(players);
            clauses.push(format!("{whose} life total can't change"));
        }
        if changes.contains(PlayerRules::CANT_GAIN_LIFE) {
            clauses.push(self.cant_gain_life(players, None));
        }
        if changes.contains(PlayerRules::PROTECTION_FROM_EVERYTHING) {
            let who = self.player(players);
            let gain = if players == Players::You {
                "gain"
            } else {
                "gains"
            };
            clauses.push(format!("{who} {gain} protection from everything"));
        }
        let hexproof_colors = changes.hexproof_colors();
        let verb = if grant {
            ("gain", "gains")
        } else {
            ("have", "has")
        };
        if changes.contains(PlayerRules::HEXPROOF) {
            clauses.push(self.stated(players, verb, |_| "hexproof".to_owned()));
        }
        if !hexproof_colors.is_empty() {
            clauses.push(self.stated(players, verb, |_| {
                super::words::hexproof_from(hexproof_colors)
            }));
        }
        if changes.contains(PlayerRules::NO_MAXIMUM_HAND_SIZE) {
            clauses.push(self.stated(players, ("have", "has"), |_| {
                "no maximum hand size".to_owned()
            }));
        }
        if changes.contains(PlayerRules::ONE_DRAW_EACH_TURN) {
            clauses.push(self.stated(players, ("can't", "can't"), |_| {
                "draw more than one card each turn".to_owned()
            }));
        }
        if changes.contains(PlayerRules::LOOK_AT_TOP_OF_LIBRARY) {
            let who = self.player(players);
            let whose = self.possessive(players);
            clauses.push(format!(
                "{who} may look at the top card of {whose} library any time"
            ));
        }
        clauses.join(" and ")
    }

    /// "Players can't gain life", "your opponents can't gain life" ([CR 119.7]), and from a
    /// resolving effect "players can't gain life this turn" or "target player can't gain life
    /// for the rest of the game" (`duration`).
    ///
    /// [CR 119.7]: https://yawgatog.com/resources/magic-rules/#R1197
    pub(super) fn cant_gain_life(
        &mut self,
        players: Players,
        duration: Option<Duration>,
    ) -> String {
        let clause = match players {
            Players::EachPlayer => "players can't gain life".to_owned(),
            Players::EachOpponent => "your opponents can't gain life".to_owned(),
            other @ (Players::You
            | Players::Target(_)
            | Players::ControllerOf(_)
            | Players::OwnerOf(_)
            | Players::ThatPlayer
            | Players::SubgameNonwinners
            | Players::EachOther(_)
            | Players::Enchanted
            | Players::DefendingPlayer
            | Players::GiftRecipient) => {
                self.stated(other, ("can't", "can't"), |_| "gain life".to_owned())
            }
        };
        lasting(clause, duration)
    }

    /// Screaming Nemesis's "If a player is dealt damage this way, they can't gain life for the
    /// rest of the game.": a rule change on players after damage, that happens only if the
    /// damage was dealt to a player ([`Condition::Did`](crate::Condition::Did) after
    /// [`Effect::DealDamage`]).
    pub(super) fn dealt_damage_this_way(then: &Effect) -> Option<Vec<String>> {
        let Effect::ChangeRule { rule, duration } = *then else {
            return None;
        };
        let Governed::Player(changes) = rule.what else {
            return None;
        };
        (changes == PlayerRules::CANT_GAIN_LIFE).then(|| {
            let clause = lasting("they can't gain life".to_owned(), Some(duration));
            vec![format!("if a player is dealt damage this way, {clause}")]
        })
    }
}

/// A rule change's clause with how long it lasts, when a resolving effect makes it.
fn lasting(clause: String, duration: Option<Duration>) -> String {
    match duration {
        None => clause,
        Some(Duration::EndOfTurn) => format!("{clause} this turn"),
        Some(Duration::UntilYourNextTurn) => format!("until your next turn, {clause}"),
        Some(Duration::WhileControlled) => {
            format!("until you lose control of the spell or the permanent it becomes, {clause}")
        }
        Some(Duration::WhileAttached) => format!("until it becomes unattached, {clause}"),
        Some(Duration::Indefinite) => format!("{clause} for the rest of the game"),
    }
}
