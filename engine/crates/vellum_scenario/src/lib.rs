//! Scenarios: black-box tests of the rules, one card at a time (architecture §17.1).
//!
//! A [`Scenario`] is a value: a [`Setup`] (where each card is, life, the turn and step), then
//! [`Action`]s, each a scripted decision or an [`Assertion`]. The value types are
//! `vellum_scenario_types`', re-exported here: a card file declares its scenarios against that
//! crate, which depends on the vocabulary alone, so only this crate, the runner, rebuilds with
//! the rules. [`run`] plays one through the engine's public decision API under the exact
//! profile, and is strict: every decision the engine offers must be scripted, so the decision
//! surface itself stays under test. [`to_json`] serializes scenarios for the oracle exporters
//! (§17.2), each with its [`trace`].

mod json;
mod run;
mod script;
mod setup;
#[cfg(test)]
mod tests;

use serde::Serialize;
use vellum_engine::card::{ManaColor, Purpose};
use vellum_engine::{DecisionKind, Seat, TurnStep, Zone};

pub use json::{Json, to_json};
pub use run::{
    DecisionVisitor, LayoutComparison, Live, TRACED, answer, describe, mana_activation, outcome,
    outcome_with, plays_alike_in_both_layouts, plays_alike_with_batches, run, trace, trace_with,
    visit, visit_with_layout, watch, watch_tagged, watch_with,
};
pub use script::{script, setup_source, source};
pub use setup::{Slots, position, with_layout};
pub use vellum_scenario_types::{
    Action, Assertion, Counters, Ending, GameFormat, P0, P1, P2, P3, P4, P5, Permanent, Pick,
    PlayerSetup, Scenario, Setup, SharedSetup, prelude,
};

/// Why a scenario failed: at which action, and what went wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub scenario: &'static str,
    /// The index of the failing action, or `None` for the setup.
    pub action: Option<usize>,
    pub message: String,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.action {
            Some(i) => write!(f, "{}: action {i}: {}", self.scenario, self.message),
            None => write!(f, "{}: setup: {}", self.scenario, self.message),
        }
    }
}

impl std::error::Error for Failure {}

/// Where the game stood when an action began, as Vellum played it: the turn, the step, the
/// open decision and the stack, with the coin flips, taps and forced answers on the way. Oracles
/// script by turn and step rather than by decision, so the exporters place each action with
/// this (§17.2).
#[derive(Clone, Debug, Serialize)]
pub struct Position {
    /// Which game these turn and step numbers belong to.
    #[serde(skip_serializing_if = "is_main_game")]
    pub subgame_depth: usize,
    pub turn: u16,
    #[serde(serialize_with = "json::variant")]
    pub step: TurnStep,
    #[serde(serialize_with = "json::seat")]
    pub active: Seat,
    /// Who answers the open decision, and what; both `None` once the game is over.
    #[serde(serialize_with = "json::optional_seat")]
    pub decider: Option<Seat>,
    /// The player the open decision belongs to, when `decider` answers it for them because
    /// `decider` controls them this turn ([CR 724.5]): "While controlling another player, a
    /// player makes all choices and decisions the controlled player is allowed to make or is
    /// told to make by the rules or by any objects." A scenario's actions name the player who
    /// answers, but an oracle scripts each choice as the controlled player's own.
    ///
    /// [CR 724.5]: https://yawgatog.com/resources/magic-rules/#R7245
    #[serde(
        serialize_with = "json::optional_seat",
        skip_serializing_if = "Option::is_none"
    )]
    pub decides_for: Option<Seat>,
    #[serde(serialize_with = "json::optional_variant")]
    pub kind: Option<DecisionKind>,
    /// What the open decision's prompt is for, by its name ([`Purpose::name`]): a kind says
    /// only the form of the answer, and an oracle asks a cost's picks, say, unlike an
    /// effect's.
    #[serde(serialize_with = "json::optional_purpose")]
    pub purpose: Option<Purpose>,
    /// The open decision is soulbond's pick of the creature that just entered, which an
    /// oracle may ask as a yes or no alone ([`Purpose::Pair`] with a count of 1).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pairs_entering: bool,
    /// The only object offered for a payment that an affirmative answer takes automatically.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sole_unless_candidate: Option<&'static str>,
    /// The maximum number of cards in a distinct-type pick. Reaching it ends the pick
    /// without a Done answer, even if another prompt of the same purpose follows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub take_by_type_limit: Option<u8>,
    /// How many cards still go to hand in the first half of a library arrangement.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hand_picks_remaining: Option<u16>,
    /// The types offered by one category of a choice about permanents to keep.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keep_by_type_category: Vec<&'static str>,
    /// The cards looked at by surveil, with duplicates. `XMage` asks for the
    /// bottommost card left on top first, which Vellum places without asking.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub surveil_look: Vec<&'static str>,
    /// The maximum number of modes the open modal spell allows when cast.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode_max: Option<u8>,
    /// The additional mana costs of a costed prompt's modes, in printed order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mode_costs: Vec<String>,
    /// The number of mana colors still to choose for the resolving instruction.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mana_choices_remaining: Option<u8>,
    /// The color picked when a convoking creature could pay more than one color.
    #[serde(
        serialize_with = "json::optional_variant",
        skip_serializing_if = "Option::is_none"
    )]
    pub convoke_color: Option<ManaColor>,
    /// The color mask of the hybrid symbol chosen for convoke.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub convoke_pair: Option<u8>,
    /// Whether the open decision chooses objects that pay a spell or ability cost.
    pub paying_objects: bool,
    /// The source zone of the cast this position is about to take.
    #[serde(
        serialize_with = "json::optional_variant",
        skip_serializing_if = "Option::is_none"
    )]
    pub cast_from: Option<Zone>,
    /// The current exact combat damage assignment, when there is a choice of amounts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub damage_choice: Option<DamageChoice>,
    /// How many actual cards each player has in their graveyard, one entry per seat.
    pub graveyard_cards: Vec<usize>,
    /// Bottom first.
    pub stack: Vec<StackItem>,
    /// Whether the open decision chooses what an entering permanent copies.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub enter_as_copy: bool,
    /// At the question of a new target for a copy of a spell, the target the copy has now,
    /// which Vellum offers first ([CR 707.10c]): "The player may leave any number of the targets
    /// unchanged". An oracle asks whether to change it before it asks for the new one.
    ///
    /// [CR 707.10c]: https://yawgatog.com/resources/magic-rules/#R70710c
    #[serde(serialize_with = "json::optional_pick")]
    pub kept: Option<Pick>,
    /// The coin flips since the previous action began, in order, so that an oracle can
    /// replay Vellum's seeded results with its own.
    pub flips: Vec<CoinFlip>,
    /// The die rolls since the previous action began, in order, so that an oracle can replay
    /// Vellum's results with its own.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rolls: Vec<DieRoll>,
    /// The permanents that became tapped since the previous action began, by name: among
    /// them the mana sources a payment tapped, which an oracle may choose differently.
    pub taps: Vec<&'static str>,
    /// The mana that permanents and spells made since the previous action began, in order:
    /// which kind each made, and whether it is restricted mana. An oracle asks the color a
    /// source of several makes and which of its mana abilities to activate.
    pub mana: Vec<ManaMade>,
    /// How the mana abilities of tapped sources paid their own activation costs.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tap_payments: Vec<ManaTapPayment>,
    /// The questions with one answer since the previous action began, which Vellum answers
    /// without asking and an oracle may ask.
    pub forced: Vec<Forced>,
    /// Complete looks put into hand without a choice since the previous action began.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub automatic_takes: Vec<AutomaticTake>,
    /// The cards that have flashback here, by name, as a Snapcaster Mage grants it: an oracle
    /// casts them with their flashback ability, which a permission to cast a card from its
    /// graveyard is not.
    pub flashback: Vec<&'static str>,
    /// The face-down permanents here, by their cards' names: an oracle names them otherwise,
    /// as they have no name (CR 708.2a).
    pub face_down: Vec<&'static str>,
    /// Face-down permanents that were cast as morphs, by their cards' names.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub morphed: Vec<&'static str>,
    /// How many creatures each player controls here, by seat: whether an effect that counts
    /// them, as overloaded Winds of Abandon's searches, does anything, where an oracle asks
    /// regardless of the count.
    pub creatures: Vec<u8>,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde requires a reference
fn is_main_game(depth: &usize) -> bool {
    *depth == 0
}

/// The source, the creature being assigned a share, and the damage still to assign.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct DamageChoice {
    pub source: &'static str,
    pub recipient: &'static str,
    pub remaining: u32,
    pub recipients: u32,
}

/// One mana that a permanent or a spell made ([CR 106.4]): "When an effect instructs a player
/// to add mana, that mana goes into a player's mana pool."
///
/// [CR 106.4]: https://yawgatog.com/resources/magic-rules/#R1064
#[derive(Clone, Copy, Debug, Serialize)]
pub struct ManaMade {
    /// The source by name.
    pub source: &'static str,
    /// Index into the position's taps, to distinguish identically named sources.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tap: Option<usize>,
    #[serde(serialize_with = "json::variant")]
    pub color: ManaColor,
    pub amount: u8,
    /// Whether the mana remembers a restriction on what it may be spent on ([CR 106.6]):
    /// "Some spells or abilities that produce mana restrict how that mana can be spent".
    ///
    /// [CR 106.6]: https://yawgatog.com/resources/magic-rules/#R1066
    pub restricted: bool,
}

/// The mana spent on a mana ability, indexed by the tap that paid its other cost.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct ManaTapPayment {
    pub tap: usize,
    pub spent: [u32; 6],
}

/// A question with one answer, as the answer a scenario would script, what its prompt was
/// for, and the turn and step it came in.
#[derive(Clone, Debug, Serialize)]
pub struct Forced {
    pub turn: u16,
    #[serde(serialize_with = "json::variant")]
    pub step: TurnStep,
    #[serde(serialize_with = "json::purpose")]
    pub purpose: Purpose,
    /// The color picked when a convoking creature could pay more than one color.
    #[serde(
        serialize_with = "json::optional_variant",
        skip_serializing_if = "Option::is_none"
    )]
    pub convoke_color: Option<ManaColor>,
    /// The color mask of the hybrid symbol chosen for convoke.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub convoke_pair: Option<u8>,
    /// Whether the forced answer declines an entry copy with no candidates.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub enter_as_copy: bool,
    /// The maximum number of modes the modal spell allows when this forced pick is made.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode_max: Option<u8>,
    /// The additional mana cost of a mode the runner picked without asking.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode_cost: Option<String>,
    /// The resolving face for a forced keep choice. The spell may have left the stack by
    /// the time an oracle exporter sees the answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep_by_type_source: Option<&'static str>,
    /// The player the question belongs to, when the answer's player answers it for them
    /// ([`Position::decides_for`]).
    #[serde(
        serialize_with = "json::optional_seat",
        skip_serializing_if = "Option::is_none"
    )]
    pub decides_for: Option<Seat>,
    #[serde(flatten, with = "json::ActionDef")]
    pub answer: Action,
}

/// A coin flip ([CR 705.2](https://yawgatog.com/resources/magic-rules/#R7052)): "If the call
/// matches the result, the player wins the flip."
#[derive(Clone, Copy, Debug, Serialize)]
pub struct CoinFlip {
    #[serde(serialize_with = "json::seat")]
    pub player: Seat,
    pub won: bool,
}

/// A die roll (see [CR 706.2](https://yawgatog.com/resources/magic-rules/#R7062)): `player`
/// rolled a die with `sides` faces and it came up `result`.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct DieRoll {
    #[serde(serialize_with = "json::seat")]
    pub player: Seat,
    pub sides: u8,
    pub result: u8,
}

/// A resolving effect put every card it looked at into the player's hand without a pick.
#[derive(Clone, Debug, Serialize)]
pub struct AutomaticTake {
    pub source: &'static str,
    #[serde(serialize_with = "json::seat")]
    pub player: Seat,
    pub cards: Vec<&'static str>,
    /// How many of the position's forced answers preceded the take.
    pub after_forced: usize,
}

/// A spell or ability on the stack.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct StackItem {
    /// The spell's name, or the name of the ability's source.
    pub name: &'static str,
    pub spell: bool,
    #[serde(serialize_with = "json::seat")]
    pub controller: Seat,
}
