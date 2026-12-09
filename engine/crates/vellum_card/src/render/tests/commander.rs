//! The keywords that let a card be one of two commanders, and encore, against the store's
//! Oracle text of cards that have them. Each face has only those abilities, so it renders the
//! keyword lines of its card's Oracle text.

use super::{one_face, render};
use crate::effect::build::{
    draw, each_opponent, for_each_player, may, sequence, target_player, you,
};
use crate::phrases::{partner_with_search, partner_with_trigger};
use crate::{Ability, CardDef, CommanderKeyword, Effect, Face, Trigger, Types, mana};

const fn creature(abilities: &'static [Ability]) -> Face {
    Face {
        types: Types::CREATURE,
        abilities,
        ..Face::EMPTY
    }
}

/// Amy Pond's first and last lines: "Partner with Rory Williams (When this creature enters,
/// target player may put Rory into their hand from their library, then shuffle.)" and "Doctor's
/// companion (You can have two commanders if the other is the Doctor.)". The trigger after the
/// keyword says nothing of its own.
#[test]
fn partner_with_and_doctors_companion() {
    static CARD: CardDef = one_face(
        "Amy Pond",
        &[creature(&[
            Ability::commander_keyword(CommanderKeyword::PartnerWith("Rory Williams")),
            partner_with_trigger(&may(target_player(), &partner_with_search("Rory Williams"))),
            Ability::commander_keyword(CommanderKeyword::DoctorsCompanion),
        ])],
    );
    assert_eq!(
        render(&CARD),
        "Partner with Rory Williams (When this creature enters, target player may put Rory into \
         their hand from their library, then shuffle.)\nDoctor's companion (You can have two \
         commanders if the other is the Doctor.)"
    );
}

/// Gut, True Soul Zealot's "Choose a Background (You can have a Background as a second
/// commander.)", Clara Oswald's "Doctor's companion", Akiri, Line-Slinger's "Partner (You can
/// have two commanders if both have partner.)" and Will the Wise's "Friends forever (You can
/// have two commanders if both have friends forever.)".
#[test]
fn each_commander_keyword_renders_its_oracle_line() {
    let line = |keyword| crate::render::render_ability(&Ability::commander_keyword(keyword));
    assert_eq!(
        line(CommanderKeyword::ChooseABackground),
        "Choose a Background (You can have a Background as a second commander.)"
    );
    assert_eq!(
        line(CommanderKeyword::DoctorsCompanion),
        "Doctor's companion (You can have two commanders if the other is the Doctor.)"
    );
    assert_eq!(
        line(CommanderKeyword::Partner),
        "Partner (You can have two commanders if both have partner.)"
    );
    assert_eq!(
        line(CommanderKeyword::FriendsForever),
        "Friends forever (You can have two commanders if both have friends forever.)"
    );
    assert_eq!(
        line(CommanderKeyword::PartnerVariant("Character select")),
        "Partner\u{2014}Character select"
    );
}

/// Trove Tracker: "When this creature dies, draw a card." and "Encore {5}{U}{U} ({5}{U}{U},
/// Exile this card from your graveyard: For each opponent, create a token copy that attacks that
/// opponent this turn if able. They gain haste. Sacrifice them at the beginning of the next end
/// step. Activate only as a sorcery.)". The delayed sacrifice says nothing of its own.
#[test]
fn encore_renders_its_keyword_and_reminder() {
    static ENCORE: Effect = for_each_player(each_opponent(), &sequence(&Ability::encore_steps(2)));
    static CARD: CardDef = one_face(
        "Trove Tracker",
        &[creature(&[
            Ability::triggered(&Trigger::DIES).effect(&draw(you(), 1)),
            Ability::encore(mana("{5}{U}{U}"), &ENCORE),
            Ability::encore_sacrifice(),
        ])],
    );
    assert_eq!(
        render(&CARD),
        "When this creature dies, draw a card.\nEncore {5}{U}{U} ({5}{U}{U}, Exile this card from \
         your graveyard: For each opponent, create a token copy that attacks that opponent this \
         turn if able. They gain haste. Sacrifice them at the beginning of the next end step. \
         Activate only as a sorcery.)"
    );
}
