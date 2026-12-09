//! The keywords that let a card be one of two commanders ([CR 702.124]): partner, partner with,
//! choose a Background, Doctor's companion and friends forever. They work before a Commander
//! game begins, so in a game of two players with 60-card decks they do nothing.
//!
//! [CR 702.124]: https://yawgatog.com/resources/magic-rules/#R702124

use crate::ids::ZoneSet;

use super::{Ability, AbilityKind, OfKind};

/// Which of the keywords of [CR 702.124] a card has ([`Ability::commander_keyword`]).
///
/// [CR 702.124]: https://yawgatog.com/resources/magic-rules/#R702124
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommanderKeyword {
    /// "Partner" ([CR 702.124h]), as Akiri, Line-Slinger has: "You may designate two
    /// legendary cards as your commander rather than one if each of them has partner."
    ///
    /// [CR 702.124h]: https://yawgatog.com/resources/magic-rules/#R702124h
    Partner,
    /// "Partner—[text]", a partner ability that pairs only with cards that have the same one
    /// ([CR 702.124i]): the text after the dash, as "Character select".
    ///
    /// [CR 702.124i]: https://yawgatog.com/resources/magic-rules/#R702124i
    PartnerVariant(&'static str),
    /// "Partner with [name]" ([CR 702.124j]), as Amy Pond has with Rory Williams: it
    /// "represents two abilities". The second is an enters trigger,
    /// [`crate::phrases::partner_with_trigger`], which the face lists right after this one.
    ///
    /// [CR 702.124j]: https://yawgatog.com/resources/magic-rules/#R702124j
    PartnerWith(&'static str),
    /// "Choose a Background" ([CR 702.124k]), as Gut, True Soul Zealot has.
    ///
    /// [CR 702.124k]: https://yawgatog.com/resources/magic-rules/#R702124k
    ChooseABackground,
    /// "Doctor's companion" ([CR 702.124m]), as Clara Oswald has.
    ///
    /// [CR 702.124m]: https://yawgatog.com/resources/magic-rules/#R702124m
    DoctorsCompanion,
    /// "Friends forever", as Will the Wise has: the "partner—Friends forever" ability of
    /// [CR 702.124i], which Oracle prints as "Friends forever".
    ///
    /// [CR 702.124i]: https://yawgatog.com/resources/magic-rules/#R702124i
    FriendsForever,
}

impl Ability {
    /// A keyword that lets a card be one of two commanders ([CR 702.124a]): "Partner abilities
    /// are keyword abilities that modify the rules for deck construction in the Commander
    /// variant". The ability works in no zone: Vellum plays games of two players with 60-card
    /// decks and no commanders, where the rules never read it. A face lists it where Oracle
    /// prints the keyword.
    ///
    /// [CR 702.124a]: https://yawgatog.com/resources/magic-rules/#R702124a
    pub const fn commander_keyword(keyword: CommanderKeyword) -> Ability {
        Ability {
            of_kind: OfKind::Commander(keyword),
            zones: ZoneSet::NONE,
            ..Ability::of(AbilityKind::Static)
        }
    }

    /// The commander keyword this ability is, if it is one ([`Ability::commander_keyword`]).
    pub const fn commander_keyword_of(&self) -> Option<CommanderKeyword> {
        if let OfKind::Commander(keyword) = self.of_kind {
            Some(keyword)
        } else {
            None
        }
    }
}
