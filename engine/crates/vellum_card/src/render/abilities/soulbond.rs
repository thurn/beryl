//! The keyword line of soulbond (`crate::ability::keywords::soulbond`), with Oracle's reminder
//! text. The second of its abilities follows the first, whose line says it
//! ([`super::says_the_next`]).

use super::Ability;

/// Soulbond's reminder text.
const REMINDER: &str = "You may pair this creature with another unpaired creature when either \
                        enters. They remain paired for as long as you control both of them.";

/// "Soulbond (You may pair ...)" for soulbond's first ability, or `None` for any other.
pub(super) fn soulbond_line(ability: &Ability, reminder: bool) -> Option<String> {
    if !ability.is_soulbond() {
        return None;
    }
    Some(if reminder {
        format!("Soulbond ({REMINDER})")
    } else {
        "Soulbond".to_owned()
    })
}
