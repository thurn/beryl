//! Labels and captions for passing priority.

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
/// The label is Arena's: "Next" on the viewer's own turn (`0VsYGs88NXA 17:05.0`,
/// `3sEoP_s4DQE 43:25.5`) and "Pass" on an opponent's (`0VsYGs88NXA 23:23.5`,
/// `3sEoP_s4DQE 57:17.0`), "Resolve" with something on the stack (`0VsYGs88NXA 22:57.5`,
/// `3sEoP_s4DQE 18:40.5`), "End Turn" where the viewer's turn ends (`0VsYGs88NXA 28:06.0`,
/// `IEXcjBn3BXk 35:37.5`), and "My Turn" over "End Turn" where an opponent's does
/// (`0VsYGs88NXA 25:31.5`, `3sEoP_s4DQE 22:22.0`).
///
/// The caption says where the pass leads: "To Combat" (`0VsYGs88NXA 17:05.0`,
/// `3sEoP_s4DQE 43:25.5`), "To Attackers" (`0VsYGs88NXA 23:23.5`, `IHPV6yRaFlk 45:44.0`),
/// "To Blockers" (`0VsYGs88NXA 55:14.5`, `qF4GF-vfc8Y 1:09:57.5`), "To First Strike Damage"
/// (`5UHzpVvUkfI 1:01:22.0`, `0VsYGs88NXA 1:06:59.0`), "To Damage" (`0VsYGs88NXA 27:40.0`,
/// `3sEoP_s4DQE 43:55.0`), "To End of Combat" (`3sEoP_s4DQE 23:41.5`, `qF4GF-vfc8Y 1:09:45.0`),
/// "To End" (`0VsYGs88NXA 28:06.5`, `IEXcjBn3BXk 35:37.5`), "To Draw" (`IEXcjBn3BXk 19:44.5`).
/// The captions of the untap step, the upkeep, the main phases and the cleanup step, a halt's
/// and the ones under an "End Turn" and under the "Pass" before an opponent's extra turn are composed.
pub(crate) const fn pass_words(
    leads: PassLeads,
    yours: bool,
    next_yours: bool,
) -> (&'static str, &'static str) {
    let pass = if yours { "Next" } else { "Pass" };
    match leads {
        PassLeads::Halt => ("End Turn", "Nothing to play"),
        PassLeads::Resolve => ("Resolve", ""),
        PassLeads::CombatDamage => (pass, "To Damage"),
        PassLeads::Step(step) => (
            pass,
            match step {
                Step::Untap => "To Untap",
                Step::Upkeep => "To Upkeep",
                Step::Draw => "To Draw",
                Step::PrecombatMain => "To Main 1",
                Step::BeginningOfCombat => "To Combat",
                Step::DeclareAttackers => "To Attackers",
                Step::DeclareBlockers => "To Blockers",
                Step::FirstStrikeDamage => "To First Strike Damage",
                Step::CombatDamage => "To Damage",
                Step::EndOfCombat => "To End of Combat",
                Step::PostcombatMain => "To Main 2",
                Step::End => "To End",
                Step::Cleanup => "To Cleanup",
            },
        ),
        PassLeads::NextTurn => match (yours, next_yours) {
            (true, false) => ("End Turn", "To Opponent's Turn"),
            (true, true) => ("End Turn", "To My Turn"),
            (false, true) => ("My Turn", "End Turn"),
            (false, false) => ("Pass", "To Opponent's Turn"),
        },
    }
}
