//! The keyword lines of evolve, mentor and renown (`crate::ability::keywords::growth`), with
//! Oracle's reminder text.

use super::Ability;
use crate::render::words::counted;

/// The keyword line of a growth keyword's ability, "Evolve (Whenever a creature you control
/// enters, ...)", or `None` for any other ability.
pub(super) fn growth_keyword(ability: &Ability, reminder: bool) -> Option<String> {
    let (keyword, text) = if ability.is_evolve() {
        (
            "Evolve".to_owned(),
            "Whenever a creature you control enters, if that creature has greater power or \
             toughness than this creature, put a +1/+1 counter on this creature."
                .to_owned(),
        )
    } else if ability.is_mentor() {
        (
            "Mentor".to_owned(),
            "Whenever this creature attacks, put a +1/+1 counter on target attacking creature \
             with lesser power."
                .to_owned(),
        )
    } else {
        let n = ability.renown_count()?;
        let counters = counted(n, "+1/+1 counter", "+1/+1 counters");
        (
            format!("Renown {n}"),
            format!(
                "When this creature deals combat damage to a player, if it isn't renowned, put \
                 {counters} on it and it becomes renowned."
            ),
        )
    };
    Some(if reminder {
        format!("{keyword} ({text})")
    } else {
        keyword
    })
}
