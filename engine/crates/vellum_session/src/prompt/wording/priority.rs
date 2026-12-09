//! Labels and captions for passing priority.

use crate::protocol::Step;
use vellum_messages::Msg;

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
pub(crate) fn pass_words(leads: PassLeads, yours: bool, next_yours: bool) -> (Msg, Msg) {
    let pass = if yours {
        Msg::prompt_pass_next()
    } else {
        Msg::prompt_pass()
    };
    let to_opponents_turn = Msg::prompt_pass_to_opponents_turn;
    match leads {
        PassLeads::Halt => (
            Msg::prompt_pass_end_turn(),
            Msg::prompt_pass_nothing_to_play(),
        ),
        PassLeads::Resolve => (Msg::prompt_pass_resolve(), Msg::default()),
        PassLeads::CombatDamage => (pass, Msg::prompt_pass_to_damage()),
        PassLeads::Step(step) => (
            pass,
            match step {
                Step::Untap => Msg::prompt_pass_to_untap(),
                Step::Upkeep => Msg::prompt_pass_to_upkeep(),
                Step::Draw => Msg::prompt_pass_to_draw(),
                Step::PrecombatMain => Msg::prompt_pass_to_main_1(),
                Step::BeginningOfCombat => Msg::prompt_pass_to_combat(),
                Step::DeclareAttackers => Msg::prompt_pass_to_attackers(),
                Step::DeclareBlockers => Msg::prompt_pass_to_blockers(),
                Step::FirstStrikeDamage => Msg::prompt_pass_to_first_strike_damage(),
                Step::CombatDamage => Msg::prompt_pass_to_damage(),
                Step::EndOfCombat => Msg::prompt_pass_to_end_of_combat(),
                Step::PostcombatMain => Msg::prompt_pass_to_main_2(),
                Step::End => Msg::prompt_pass_to_end(),
                Step::Cleanup => Msg::prompt_pass_to_cleanup(),
            },
        ),
        PassLeads::NextTurn => match (yours, next_yours) {
            (true, false) => (Msg::prompt_pass_end_turn(), to_opponents_turn()),
            (true, true) => (Msg::prompt_pass_end_turn(), Msg::prompt_pass_to_my_turn()),
            (false, true) => (Msg::prompt_pass_my_turn(), Msg::prompt_pass_end_turn()),
            (false, false) => (Msg::prompt_pass(), to_opponents_turn()),
        },
    }
}
