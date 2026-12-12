//! The keyword lines of the abilities that let a card be one of two commanders
//! ([CR 702.124]), with Oracle's reminder text.
//!
//! [CR 702.124]: https://yawgatog.com/resources/magic-rules/#R702124

use super::{Ability, Ctx};
use crate::ability::CommanderKeyword;

impl Ctx {
    /// "Partner", "Partner—Character select", "Partner with Rory Williams (When this creature
    /// enters, ...)", "Choose a Background (...)", "Doctor's companion (...)" or "Friends
    /// forever (...)", of an ability [`Ability::commander_keyword`] makes.
    pub(super) fn commander_line(&self, ability: &Ability, reminder: bool) -> Option<String> {
        let (keyword, note) = match ability.commander_keyword_of()? {
            CommanderKeyword::Partner => (
                "Partner".to_owned(),
                "You can have two commanders if both have partner.".to_owned(),
            ),
            CommanderKeyword::PartnerVariant(text) => {
                return Some(format!("Partner\u{2014}{text}"));
            }
            CommanderKeyword::PartnerWith(name) => (
                format!("Partner with {name}"),
                format!(
                    "When {} enters, target player may put {} into their hand from their \
                     library, then shuffle.",
                    self.this,
                    short_name(name)
                ),
            ),
            CommanderKeyword::ChooseABackground => (
                "Choose a Background".to_owned(),
                "You can have a Background as a second commander.".to_owned(),
            ),
            CommanderKeyword::DoctorsCompanion => (
                "Doctor's companion".to_owned(),
                "You can have two commanders if the other is the Doctor.".to_owned(),
            ),
            CommanderKeyword::FriendsForever => (
                "Friends forever".to_owned(),
                "You can have two commanders if both have friends forever.".to_owned(),
            ),
        };
        Some(if reminder {
            format!("{keyword} ({note})")
        } else {
            keyword
        })
    }
}

/// Whether the line of this ability says the ability the face lists after it too: partner
/// with's line says its enters trigger ([`crate::phrases::partner_with_trigger`]), and
/// soulbond's says [`Ability::soulbond_other`].
pub(crate) fn says_the_next(ability: &Ability) -> bool {
    matches!(
        ability.commander_keyword_of(),
        Some(CommanderKeyword::PartnerWith(_))
    ) || ability.is_soulbond()
}

/// The name partner with's reminder text calls the other card by: its first word, as "Rory"
/// of "Rory Williams" and "Pir" of "Pir, Imaginative Rascal".
fn short_name(name: &str) -> &str {
    let end = name.find([' ', ',']).unwrap_or(name.len());
    &name[..end]
}
