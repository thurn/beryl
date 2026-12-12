//! Combo shortcuts: a loop a player can start with one button instead of repeating its steps
//! by hand, such as casting the same spell again and again until the opponent loses.
//!
//! A combo is data, one [`ComboDef`] per file in `vellum_cards`' `src/combos/`, the way a
//! card is. The session offers one when its pieces are where the definition says and a trial
//! run on a copy of the game reaches the outcome. It then plays each iteration as real casts,
//! activations, triggers and resolutions, answering the combo player's decisions from
//! [`ComboDef::answers`], so a card that changes how the loop ends (one that stops a player
//! from losing, say) changes it exactly as it would in play by hand.

use crate::{Castings, ObjectAbility, Purpose, Zone};

/// One combo: the cards it needs, one iteration of the loop, how the session answers the
/// decisions an iteration raises, and how many times it repeats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComboDef {
    /// The card the loop repeats; the button names it.
    pub card: &'static str,
    /// Cards that must be in these zones, under the human's control or ownership as the zone
    /// implies: controlled on the battlefield, owned in the hand, library, graveyard or exile.
    pub pieces: &'static [(&'static str, Zone)],
    /// One iteration, in order.
    pub iteration: &'static [ComboStep],
    /// How the session answers each decision the iteration raises for the combo's player: the
    /// first answer whose `purpose` matches and whose `pick` names a current candidate. A
    /// decision with no such answer stops the combo.
    pub answers: &'static [ComboAnswer],
    pub outcome: ComboOutcome,
}

/// One step of a combo's iteration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComboStep {
    /// At a priority decision: cast `card` from where [`ComboDef::pieces`] puts it, with the
    /// casting options `costs`.
    Cast { card: &'static str, costs: Castings },
    /// At a priority decision: activate `ability` of the permanent `card`.
    Activate {
        card: &'static str,
        ability: ObjectAbility,
    },
    /// At a priority decision: tap the permanent `card` for the mana of its mana ability, which
    /// priority offers on its own when the ability is a plain `{T}` ability that makes mana.
    /// The mana ability uses no stack.
    TapForMana { card: &'static str },
    /// Both players pass until the top of the stack resolves.
    Pass,
}

/// How the session answers one kind of decision during a combo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComboAnswer {
    /// The purpose of the prompt this answers.
    pub purpose: Purpose,
    pub pick: ComboPick,
}

/// Which candidate a [`ComboAnswer`] picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComboPick {
    /// The candidate that is the object, dungeon or room with this name.
    Named(&'static str),
    /// The opponent (a player target or choice).
    Opponent,
    /// The combo's player.
    You,
    Yes,
    No,
    /// The session's own default answer for this purpose: the payment the engine proposes, or
    /// for a scry, keeping the card on top.
    Default,
}

/// How long a combo runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComboOutcome {
    /// Repeat until the game ends. Offered only if the trial run ends the game with the combo's
    /// player winning.
    Win,
    /// The player chooses how many iterations, from 1 to `max`, starting at `default`.
    Times { default: u32, max: u32 },
}
