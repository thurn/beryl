//! The keywords that trigger on a declaration of attackers, exalted and battle cry, as Oracle
//! prints them.

use crate::ability::Ability;

/// Exalted's or battle cry's whole ability as its keyword, with Oracle's reminder text when
/// `reminder` is set: "Exalted (Whenever a creature you control attacks alone, that creature
/// gets +1/+1 until end of turn.)".
pub(super) fn attack_keyword(ability: &Ability, reminder: bool) -> Option<String> {
    let (keyword, reminder_text) = if ability.is_exalted() {
        (
            "Exalted",
            "Whenever a creature you control attacks alone, that creature gets +1/+1 until end \
             of turn.",
        )
    } else if ability.is_battle_cry() {
        (
            "Battle cry",
            "Whenever this creature attacks, each other attacking creature gets +1/+0 until end \
             of turn.",
        )
    } else {
        return None;
    };
    Some(if reminder {
        format!("{keyword} ({reminder_text})")
    } else {
        keyword.to_owned()
    })
}
