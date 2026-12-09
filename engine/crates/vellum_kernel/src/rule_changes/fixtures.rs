//! Rule changes and a card that names them, for tests of the card table.
//!
//! Implements: none. Test fixtures for rule changes.

use vellum_card::{
    Ability, CardDef, Condition, Face, Filter, Governed, Objects, Players, RuleChange, Types, When,
};

use crate::format::Format;
use crate::table::{CardTable, GameTable};

/// "You may cast sorcery spells as though they had flash."
pub(crate) static FLASH: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::CastSpells(Filter::Types(Types::SORCERY)),
    when: When::AsInstant,
};

/// "Each opponent can cast spells only any time they could cast a sorcery."
pub(crate) static LIMIT: RuleChange = RuleChange {
    players: Players::EachOpponent,
    what: Governed::CastSpells(Filter::Any),
    when: When::OnlyAsSorcery,
};

/// "You may activate this permanent's loyalty abilities any time you could cast an
/// instant."
pub(crate) static LOYALTY: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::ActivateLoyaltyAbilities(Objects::This),
    when: When::AsInstant,
};

/// A planeswalker whose static abilities make [`LIMIT`] and, as long as it entered this
/// turn, [`LOYALTY`], and a loyalty ability of it whose effect starts [`FLASH`].
pub(crate) static WALKER: CardDef = CardDef {
    name: "Walker",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::PLANESWALKER,
        loyalty: Some(3),
        abilities: &[
            Ability::rule_change(&LOYALTY).only_if(&Condition::EnteredThisTurn(Objects::This)),
            Ability::rule_change(&LIMIT),
            Ability::loyalty(1).starting(&FLASH),
        ],
        ..Face::EMPTY
    }],
    tokens: &[],
};

pub(crate) static WALKERS: CardTable = CardTable::new(&[&WALKER]);

/// The table of a game with a [`WALKER`] in it.
pub(crate) fn table() -> GameTable {
    GameTable::new(Format::CONSTRUCTED, &WALKERS, [&[(1, "Walker")], &[]]).unwrap()
}
