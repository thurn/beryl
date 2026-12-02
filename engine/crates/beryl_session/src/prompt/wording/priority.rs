//! Labels and captions for passing priority.

use super::{BLANK, Worded, composed, seen};
use crate::protocol::Step;

/// Where a pass of priority leads, for the pass button's words ([`pass_words`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PassLeads {
    /// The session halts the viewer where passing is all they can do.
    Halt,
    /// The top of the stack resolves.
    Resolve,
    /// Combat damage is dealt.
    CombatDamage,
    /// On to this step of the turn.
    Step(Step),
    /// The turn ends.
    NextTurn,
}

/// The pass button's label and the caption under it, by where passing leads, whether the
/// turn is the viewer's (`yours`) and whether the turn after it is (`next_yours`: an extra
/// turn makes it the same side's again).
///
/// The label is Arena's: "Next" on the viewer's own turn and "Pass" on an opponent's,
/// "Resolve" with something on the stack, "End Turn" where the viewer's turn ends, and "My
/// Turn" over "End Turn" where an opponent's does. The caption says where the pass leads. The
/// captions of the untap step, the upkeep, the main phases and the cleanup step, a halt's and
/// the ones under an "End Turn" and under the "Pass" before an opponent's extra turn are
/// composed.
pub(crate) const fn pass_words(
    leads: PassLeads,
    yours: bool,
    next_yours: bool,
) -> (Worded, Worded) {
    let pass = if yours { NEXT } else { PASS };
    match leads {
        PassLeads::Halt => (END_TURN, composed("Nothing to play")),
        PassLeads::Resolve => (
            seen("Resolve", &["0VsYGs88NXA 22:57.5", "3sEoP_s4DQE 18:40.5"]),
            BLANK,
        ),
        PassLeads::CombatDamage => (pass, TO_DAMAGE),
        PassLeads::Step(step) => (
            pass,
            match step {
                Step::Untap => composed("To Untap"),
                Step::Upkeep => composed("To Upkeep"),
                Step::Draw => seen("To Draw", &["IEXcjBn3BXk 19:44.5"]),
                Step::PrecombatMain => composed("To Main 1"),
                Step::BeginningOfCombat => {
                    seen("To Combat", &["0VsYGs88NXA 17:05.0", "3sEoP_s4DQE 43:25.5"])
                }
                Step::DeclareAttackers => seen(
                    "To Attackers",
                    &["0VsYGs88NXA 23:23.5", "IHPV6yRaFlk 45:44.0"],
                ),
                Step::DeclareBlockers => seen(
                    "To Blockers",
                    &["0VsYGs88NXA 55:14.5", "qF4GF-vfc8Y 1:09:57.5"],
                ),
                Step::FirstStrikeDamage => seen(
                    "To First Strike Damage",
                    &["5UHzpVvUkfI 1:01:22.0", "0VsYGs88NXA 1:06:59.0"],
                ),
                Step::CombatDamage => TO_DAMAGE,
                Step::EndOfCombat => seen(
                    "To End of Combat",
                    &["3sEoP_s4DQE 23:41.5", "qF4GF-vfc8Y 1:09:45.0"],
                ),
                Step::PostcombatMain => composed("To Main 2"),
                Step::End => seen("To End", &["0VsYGs88NXA 28:06.5", "IEXcjBn3BXk 35:37.5"]),
                Step::Cleanup => composed("To Cleanup"),
            },
        ),
        PassLeads::NextTurn => match (yours, next_yours) {
            (true, false) => (END_TURN, TO_OPPONENTS_TURN),
            (true, true) => (END_TURN, composed("To My Turn")),
            (false, true) => (seen("My Turn", MY_TURN), seen("End Turn", MY_TURN)),
            (false, false) => (PASS, TO_OPPONENTS_TURN),
        },
    }
}

const NEXT: Worded = seen("Next", &["0VsYGs88NXA 17:05.0", "3sEoP_s4DQE 43:25.5"]);
const PASS: Worded = seen("Pass", &["0VsYGs88NXA 23:23.5", "3sEoP_s4DQE 57:17.0"]);
const END_TURN: Worded = seen("End Turn", &["0VsYGs88NXA 28:06.0", "IEXcjBn3BXk 35:37.5"]);
const TO_DAMAGE: Worded = seen("To Damage", &["0VsYGs88NXA 27:40.0", "3sEoP_s4DQE 43:55.0"]);
const TO_OPPONENTS_TURN: Worded = composed("To Opponent's Turn");
const MY_TURN: &[&str] = &["0VsYGs88NXA 25:31.5", "3sEoP_s4DQE 22:22.0"];
