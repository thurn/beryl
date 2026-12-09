//! Encore's keyword line ([CR 702.141a]), with Oracle's reminder text.
//!
//! [CR 702.141a]: https://yawgatog.com/resources/magic-rules/#R702141a

use super::{Ability, mana_text};

/// "Encore {5}{U}{U}", with Oracle's reminder text where `reminder` asks for it, of the
/// ability [`Ability::encore`] makes. Its delayed sacrifice is an ability an effect makes,
/// which says nothing of its own.
pub(super) fn encore_line(ability: &Ability, reminder: bool) -> Option<String> {
    let mana = mana_text(ability.encore_mana()?);
    Some(if reminder {
        format!(
            "Encore {mana} ({mana}, Exile this card from your graveyard: For each opponent, \
             create a token copy that attacks that opponent this turn if able. They gain haste. \
             Sacrifice them at the beginning of the next end step. Activate only as a sorcery.)"
        )
    } else {
        format!("Encore {mana}")
    })
}
