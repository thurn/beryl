//! The keyword lines of the abilities that trigger as their permanent dies: persist, undying,
//! modular and soulshift (`crate::ability::keywords::dies`), with Oracle's reminder text.

use super::Ability;
use crate::render::words::counted;

/// The keyword line of a dies keyword's ability, "Undying (When this creature dies, ...)", or
/// `None` for any other ability. Modular's dies trigger has no line of its own: the line of the
/// replacement before it says both halves ([`super::part_of_keyword`]).
pub(super) fn dies_keyword(ability: &Ability, reminder: bool) -> Option<String> {
    let (keyword, text) = if ability.is_persist() {
        (
            "Persist".to_owned(),
            "When this creature dies, if it had no -1/-1 counters on it, return it to the \
             battlefield under its owner's control with a -1/-1 counter on it."
                .to_owned(),
        )
    } else if ability.is_undying() {
        (
            "Undying".to_owned(),
            "When this creature dies, if it had no +1/+1 counters on it, return it to the \
             battlefield under its owner's control with a +1/+1 counter on it."
                .to_owned(),
        )
    } else if let Some(n) = ability.modular_count() {
        let counters = counted(n, "+1/+1 counter", "+1/+1 counters");
        (
            format!("Modular {n}"),
            format!(
                "This creature enters with {counters} on it. When it dies, you may put its \
                 +1/+1 counters on target artifact creature."
            ),
        )
    } else {
        let n = ability.soulshift_count()?;
        (
            format!("Soulshift {n}"),
            format!(
                "When this creature dies, you may return target Spirit card with mana value \
                 {n} or less from your graveyard to your hand."
            ),
        )
    };
    Some(if reminder {
        format!("{keyword} ({text})")
    } else {
        keyword
    })
}
